use crate::api::dto::{
    AiRequest, CliRuntimeCapabilities, CliRuntimeInfo, CodeServerInfo, CreateCodeServerRequest,
    UpdateWorkspaceFilesRequest, WorkspaceFile,
};
use crate::cli::client::{ApiClient, BackupSummary, UpdateCheckSummary, UploadedMaterial};
use crate::cli::config::{
    default_config_path, default_profile_session_path, load_config, save_config, CliConfig,
    ConnectionProfile, RuntimePreference,
};
use crate::cli::paths::home_dir;
use crate::cli::session::{
    clear_session, default_session_path, load_session, save_session, SessionSnapshot, StoredSession,
};
use crate::domain::models::{
    AddAiMessagePayload, Codelab, CreateCodelab, CreateInlineCommentPayload, CreateMaterial,
    CreateQuiz, CreateStep, Material, Quiz, QuizSubmissionPayload, ReplyInlineCommentPayload,
    SaveAiConversationPayload, Step, UpdateStepsPayload,
};
use crate::infrastructure::db_models::AuditLog;
use crate::mcp::{serve_stdio, McpServerState};
use crate::middleware::auth::now_epoch_seconds;
use crate::utils::crypto::encrypt_with_password;
use anyhow::{anyhow, bail, Context, Result};
use dialoguer::{theme::ColorfulTheme, Input, MultiSelect, Password, Select};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
use std::time::Duration;

#[derive(Debug, Clone)]
struct GlobalOptions {
    base_url: Option<String>,
    session_file: Option<PathBuf>,
    config_file: PathBuf,
    profile: Option<String>,
    json: bool,
}

impl Default for GlobalOptions {
    fn default() -> Self {
        Self {
            base_url: env::var("OPEN_CODELABS_BASE_URL").ok(),
            session_file: env::var_os("OPEN_CODELABS_SESSION_FILE").map(PathBuf::from),
            config_file: default_config_path(),
            profile: env::var("OPEN_CODELABS_PROFILE").ok(),
            json: false,
        }
    }
}

#[derive(Debug)]
enum Command {
    Help,
    Init(InitCommand),
    Admin(AdminCommand),
    Auth(AuthCommand),
    Connect(ConnectCommand),
    Public(PublicCommand),
    Mcp(McpCommand),
    Bench(BenchCommand),
    Run(RunCommand),
    Ps(PsCommand),
    Logs(LogsCommand),
    Restart(RestartCommand),
    Down(DownCommand),
    Login(LoginCommand),
    Logout,
    Session,
    Codelab(CodelabCommand),
    Backup(BackupCommand),
    Audit(AuditCommand),
    Workspace(WorkspaceCommand),
    Attendee(AttendeeCommand),
    HelpDesk(HelpDeskCommand),
    Feedback(FeedbackCommand),
    Materials(MaterialCommand),
    Quiz(QuizCommand),
    Submission(SubmissionCommand),
    Chat(ChatCommand),
    Upload(UploadCommand),
    Inline(InlineCommand),
    Ai(AiCommand),
}

#[derive(Debug)]
struct LoginCommand {
    admin_id: String,
    admin_pw: String,
}

#[derive(Debug, Default)]
struct InitCommand;

#[derive(Debug)]
enum AuthCommand {
    Login(AuthLoginCommand),
    Logout,
    Status,
}

#[derive(Debug, Default)]
struct AuthLoginCommand {
    no_open: bool,
}

#[derive(Debug)]
enum ConnectCommand {
    Add {
        name: String,
        url: String,
        runtime: RuntimePreference,
        activate: bool,
    },
    Use {
        name: Option<String>,
    },
    List,
    Status,
}

#[derive(Debug)]
enum PublicCommand {
    Up(PublicUpCommand),
    Status,
    Down,
}

#[derive(Debug)]
enum McpCommand {
    Serve,
}

#[derive(Debug)]
struct BenchCommand {
    target: BenchTarget,
    args: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BenchTarget {
    Local,
    Ops,
    Ws,
}

impl BenchTarget {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "local" => Some(Self::Local),
            "ops" => Some(Self::Ops),
            "ws" => Some(Self::Ws),
            _ => None,
        }
    }

    fn as_str(&self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Ops => "ops",
            Self::Ws => "ws",
        }
    }

    fn binary_name(&self) -> &'static str {
        match self {
            Self::Local => "local_bench",
            Self::Ops => "ops_bench",
            Self::Ws => "ws_bench",
        }
    }
}

#[derive(Debug)]
struct PublicUpCommand {
    tunnel: PublicTunnelKind,
    port: Option<u16>,
    log_file: Option<PathBuf>,
    no_open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PublicTunnelKind {
    Ngrok,
    Bore,
    Cloudflare,
}

impl PublicTunnelKind {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "ngrok" => Some(Self::Ngrok),
            "bore" => Some(Self::Bore),
            "cloudflare" => Some(Self::Cloudflare),
            _ => None,
        }
    }

    fn as_str(&self) -> &'static str {
        match self {
            Self::Ngrok => "ngrok",
            Self::Bore => "bore",
            Self::Cloudflare => "cloudflare",
        }
    }
}

#[derive(Debug)]
struct RunCommand {
    engine: RunEnginePreference,
    postgres: bool,
    pull: bool,
    open: bool,
    admin_id: String,
    admin_pw: String,
    data_dir: Option<PathBuf>,
    frontend_port: u16,
    backend_port: u16,
    image_registry: String,
    image_namespace: String,
    image_tag: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RunEnginePreference {
    Auto,
    Docker,
    Podman,
}

impl RunEnginePreference {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "docker" => Some(Self::Docker),
            "podman" => Some(Self::Podman),
            _ => None,
        }
    }

    fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Docker => "docker",
            Self::Podman => "podman",
        }
    }
}

#[derive(Debug)]
struct PsCommand {
    service: Option<String>,
}

#[derive(Debug)]
struct LogsCommand {
    service: Option<String>,
    tail: Option<usize>,
    follow: bool,
}

#[derive(Debug)]
struct RestartCommand {
    service: Option<String>,
}

#[derive(Debug)]
struct DownCommand {
    volumes: bool,
}

#[derive(Debug)]
enum AdminCommand {
    Settings {
        gemini_api_key: String,
        admin_password: Option<String>,
    },
    Updates,
}

#[derive(Debug)]
enum CodelabCommand {
    List,
    Reference,
    Get {
        id: String,
    },
    Create(CreateCodelabCommand),
    Update {
        id: String,
        command: CreateCodelabCommand,
    },
    Delete {
        id: String,
    },
    Copy {
        id: String,
    },
    Export {
        id: String,
        output: Option<PathBuf>,
    },
    Import {
        file: PathBuf,
    },
    Pull {
        id: String,
        output: Option<PathBuf>,
        format: ManifestFormat,
    },
    Validate {
        manifest: PathBuf,
    },
    Push {
        manifest: PathBuf,
        id: Option<String>,
        upsert_by_title: bool,
        write_id: bool,
        dry_run: bool,
        skip_workspace: bool,
    },
    Status {
        id: String,
    },
    PushSteps {
        id: String,
        file: PathBuf,
    },
}

#[derive(Debug)]
struct CreateCodelabCommand {
    title: String,
    description: String,
    author: String,
    is_public: bool,
    quiz_enabled: bool,
    require_quiz: bool,
    require_feedback: bool,
    require_submission: bool,
    guide_file: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ManifestFormat {
    Yaml,
    Json,
}

impl ManifestFormat {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "yaml" | "yml" => Some(Self::Yaml),
            "json" => Some(Self::Json),
            _ => None,
        }
    }

    fn default_manifest_name(&self) -> &'static str {
        match self {
            Self::Yaml => "codelab.yaml",
            Self::Json => "codelab.json",
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_workspace_structure_type() -> String {
    "folder".to_string()
}

#[derive(Debug, Serialize, Deserialize)]
struct CodelabManifest {
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    title: String,
    description: String,
    author: String,
    #[serde(default = "default_true")]
    is_public: bool,
    #[serde(default)]
    quiz_enabled: bool,
    #[serde(default)]
    require_quiz: bool,
    #[serde(default)]
    require_feedback: bool,
    #[serde(default)]
    require_submission: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    guide_markdown: Option<String>,
    #[serde(default)]
    steps: Vec<CodelabManifestStep>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    quizzes: Vec<CreateQuiz>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    materials: Vec<CodelabManifestMaterial>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<CodelabManifestWorkspace>,
}

#[derive(Debug, Serialize, Deserialize)]
struct CodelabManifestStep {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    title: String,
    file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    duration: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize)]
struct CodelabManifestMaterial {
    title: String,
    #[serde(rename = "type")]
    material_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CodelabManifestWorkspace {
    #[serde(default = "default_workspace_structure_type")]
    structure_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    starter_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    final_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    exclude: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    snapshots: Vec<CodelabManifestWorkspaceSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CodelabManifestWorkspaceSnapshot {
    step_number: i32,
    #[serde(rename = "type")]
    snapshot_type: String,
    dir: String,
}

#[derive(Debug)]
enum BackupCommand {
    Export { output: Option<PathBuf> },
    Inspect { file: PathBuf },
    Restore { file: PathBuf },
}

#[derive(Debug)]
enum AuditCommand {
    Logs {
        limit: Option<usize>,
        offset: Option<usize>,
        action: Option<String>,
        codelab_id: Option<String>,
    },
}

#[derive(Debug)]
enum WorkspaceCommand {
    Create {
        codelab_id: String,
        structure_type: Option<String>,
        files_json: Option<PathBuf>,
        dir: Option<PathBuf>,
        exclude: Vec<String>,
    },
    Info {
        codelab_id: String,
    },
    Download {
        codelab_id: String,
        output: Option<PathBuf>,
    },
    Delete {
        codelab_id: String,
    },
    Branches {
        codelab_id: String,
    },
    BranchCreate {
        codelab_id: String,
        step_number: i32,
        branch_type: String,
    },
    BranchFiles {
        codelab_id: String,
        branch: String,
    },
    BranchRead {
        codelab_id: String,
        branch: String,
        file: String,
    },
    BranchUpdate {
        codelab_id: String,
        branch: String,
        files_json: Option<PathBuf>,
        dir: Option<PathBuf>,
        exclude: Vec<String>,
        delete_json: Option<PathBuf>,
        commit_message: Option<String>,
    },
    Folders {
        codelab_id: String,
    },
    FolderCreate {
        codelab_id: String,
        step_number: i32,
        folder_type: String,
        files_json: Option<PathBuf>,
        dir: Option<PathBuf>,
        exclude: Vec<String>,
    },
    FolderFiles {
        codelab_id: String,
        folder: String,
    },
    FolderRead {
        codelab_id: String,
        folder: String,
        file: String,
    },
    FolderUpdate {
        codelab_id: String,
        folder: String,
        files_json: Option<PathBuf>,
        dir: Option<PathBuf>,
        exclude: Vec<String>,
        delete_json: Option<PathBuf>,
    },
    SyncDir {
        codelab_id: String,
        structure_type: String,
        starter_dir: Option<PathBuf>,
        final_dir: Option<PathBuf>,
        step_number: i32,
        final_step_number: Option<i32>,
        exclude: Vec<String>,
    },
}

#[derive(Debug)]
enum AttendeeCommand {
    Join {
        codelab_id: String,
        name: String,
        code: String,
        email: Option<String>,
    },
    List {
        codelab_id: String,
    },
    Complete {
        codelab_id: String,
    },
    Certificate {
        attendee_id: Option<String>,
    },
}

#[derive(Debug)]
enum HelpDeskCommand {
    Request {
        codelab_id: String,
        step_number: i32,
    },
    List {
        codelab_id: String,
    },
    Resolve {
        codelab_id: String,
        help_id: String,
    },
}

#[derive(Debug)]
enum FeedbackCommand {
    Submit {
        codelab_id: String,
        difficulty: String,
        satisfaction: String,
        comment: Option<String>,
    },
    List {
        codelab_id: String,
    },
}

#[derive(Debug)]
enum MaterialCommand {
    List {
        codelab_id: String,
    },
    Upload {
        file: PathBuf,
    },
    Add {
        codelab_id: String,
        title: String,
        material_type: String,
        link_url: Option<String>,
        file_path: Option<String>,
    },
    Delete {
        codelab_id: String,
        material_id: String,
    },
}

#[derive(Debug)]
enum QuizCommand {
    List { codelab_id: String },
    Update { codelab_id: String, file: PathBuf },
    Submit { codelab_id: String, file: PathBuf },
    Submissions { codelab_id: String },
}

#[derive(Debug)]
enum SubmissionCommand {
    List {
        codelab_id: String,
    },
    File {
        codelab_id: String,
        attendee_id: Option<String>,
        file: PathBuf,
    },
    Link {
        codelab_id: String,
        attendee_id: Option<String>,
        url: String,
        title: Option<String>,
    },
    Delete {
        codelab_id: String,
        attendee_id: Option<String>,
        submission_id: String,
    },
}

#[derive(Debug)]
enum ChatCommand {
    History { codelab_id: String },
}

#[derive(Debug)]
enum UploadCommand {
    Image { file: PathBuf },
}

#[derive(Debug)]
enum InlineCommand {
    List {
        codelab_id: String,
        target_type: Option<String>,
        target_step_id: Option<String>,
    },
    Create {
        codelab_id: String,
        file: PathBuf,
    },
    Reply {
        codelab_id: String,
        thread_id: String,
        file: PathBuf,
    },
    Delete {
        codelab_id: String,
        thread_id: String,
        comment_id: String,
    },
}

#[derive(Debug)]
enum AiCommand {
    Conversations {
        codelab_id: String,
    },
    Stream {
        file: PathBuf,
    },
    Save {
        file: PathBuf,
    },
    Threads,
    ThreadCreate {
        title: String,
        codelab_id: Option<String>,
    },
    ThreadDelete {
        thread_id: String,
    },
    Messages {
        thread_id: String,
    },
    MessageAdd {
        thread_id: String,
        file: PathBuf,
    },
}

#[derive(Debug, Serialize)]
struct ConnectStatusOutput {
    profile: Option<String>,
    base_url: String,
    session_file: PathBuf,
    runtime_preference: String,
    runtime: String,
    version: Option<String>,
    reachable: bool,
    auth_methods: Vec<String>,
    capabilities: CliRuntimeCapabilities,
    probe_error: Option<String>,
}

#[derive(Debug, Serialize)]
struct AuthStatusOutput {
    authenticated: bool,
    profile: Option<String>,
    base_url: String,
    session_file: PathBuf,
    subject: Option<String>,
    role: Option<String>,
    codelab_id: Option<String>,
    expires_at: Option<usize>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct RunOutput {
    engine: String,
    runtime_dir: PathBuf,
    compose_file: PathBuf,
    frontend_url: String,
    backend_url: String,
    admin_url: String,
    attendee_url: String,
    admin_id: String,
    admin_password_hint: String,
    postgres: bool,
    compose_command: String,
    logs_command: String,
    stop_command: String,
}

#[derive(Debug, Serialize)]
struct PublicTunnelOutput {
    tunnel: String,
    port: u16,
    pid: u32,
    public_url: Option<String>,
    admin_url: Option<String>,
    attendee_url: Option<String>,
    api_url: Option<String>,
    log_file: PathBuf,
    command: String,
}

#[derive(Debug, Serialize)]
struct PublicTunnelStatusOutput {
    active: bool,
    tunnel: Option<String>,
    port: Option<u16>,
    pid: Option<u32>,
    process_running: bool,
    public_url: Option<String>,
    admin_url: Option<String>,
    attendee_url: Option<String>,
    api_url: Option<String>,
    log_file: Option<PathBuf>,
    command: Option<String>,
    note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LocalStackState {
    engine: RunEnginePreference,
    compose_file: PathBuf,
    runtime_dir: PathBuf,
    data_dir: PathBuf,
    frontend_url: String,
    backend_url: String,
    admin_url: String,
    admin_id: String,
    postgres: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PublicTunnelState {
    tunnel: PublicTunnelKind,
    port: u16,
    pid: u32,
    public_url: Option<String>,
    admin_url: Option<String>,
    attendee_url: Option<String>,
    api_url: Option<String>,
    log_file: PathBuf,
    command: String,
    started_at: u64,
}

#[derive(Debug)]
struct HelpRequested {
    topic: String,
}

impl std::fmt::Display for HelpRequested {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Help requested for `{}`", self.topic)
    }
}

impl std::error::Error for HelpRequested {}

#[derive(Debug, Clone, Copy)]
enum ComposeCommandKind {
    DockerPlugin,
    DockerStandalone,
    PodmanPlugin,
    PodmanStandalone,
}

impl ComposeCommandKind {
    fn label(&self) -> &'static str {
        match self {
            Self::DockerPlugin => "docker compose",
            Self::DockerStandalone => "docker-compose",
            Self::PodmanPlugin => "podman compose",
            Self::PodmanStandalone => "podman-compose",
        }
    }

    fn build_command(&self) -> ProcessCommand {
        let command = match self {
            Self::DockerPlugin | Self::PodmanPlugin => {
                let mut command = ProcessCommand::new(match self {
                    Self::DockerPlugin => "docker",
                    Self::PodmanPlugin => "podman",
                    _ => unreachable!(),
                });
                command.arg("compose");
                command
            }
            Self::DockerStandalone => ProcessCommand::new("docker-compose"),
            Self::PodmanStandalone => ProcessCommand::new("podman-compose"),
        };
        command
    }

    fn format_command(&self, args: &[String]) -> String {
        let mut parts = vec![self.label().to_string()];
        parts.extend(args.iter().map(|arg| format_shell_arg(arg)));
        parts.join(" ")
    }
}

#[derive(Debug, Clone)]
struct ContainerEngineSelection {
    compose: ComposeCommandKind,
}

impl ContainerEngineSelection {
    fn label(&self) -> &'static str {
        self.compose.label()
    }
}

#[derive(Debug)]
struct EngineInspection {
    preference: RunEnginePreference,
    compose: Option<ComposeCommandKind>,
    ready: bool,
    summary: String,
    guidance: Vec<String>,
}

pub async fn entry() -> Result<()> {
    let (global, command) = match parse_cli() {
        Ok(parsed) => parsed,
        Err(error) => {
            if let Some(help) = error.downcast_ref::<HelpRequested>() {
                print_help_topic(&help.topic);
                return Ok(());
            }
            return Err(error);
        }
    };
    if matches!(command, Command::Help) {
        print_help();
        return Ok(());
    }
    run(global, command).await
}

async fn run(global: GlobalOptions, command: Command) -> Result<()> {
    match command {
        Command::Help => {
            print_help();
        }
        Command::Init(command) => {
            run_init_command(&global, command).await?;
        }
        Command::Admin(command) => {
            run_admin_command(&global, command).await?;
        }
        Command::Auth(command) => {
            run_auth_command(&global, command).await?;
        }
        Command::Connect(command) => {
            run_connect_command(&global, command).await?;
        }
        Command::Public(command) => {
            run_public_command(&global, command).await?;
        }
        Command::Mcp(command) => {
            run_mcp_command(&global, command).await?;
        }
        Command::Bench(command) => {
            run_bench_command(command)?;
        }
        Command::Run(command) => {
            run_run_command(&global, command)?;
        }
        Command::Ps(command) => {
            run_ps_command(&global, command)?;
        }
        Command::Logs(command) => {
            run_logs_command(&global, command)?;
        }
        Command::Restart(command) => {
            run_restart_command(&global, command)?;
        }
        Command::Down(command) => {
            run_down_command(&global, command)?;
        }
        Command::Login(command) => {
            let config = load_config(&global.config_file)?;
            let active_profile = resolve_active_profile(&global, &config)?;
            let session_file = resolve_session_file(&global, active_profile.as_ref());
            let base_url = resolve_base_url(
                global.base_url.as_deref(),
                active_profile.as_ref().map(|(_, profile)| profile),
                None,
            );
            let client = ApiClient::new(base_url, None)?;
            let session = client
                .login_admin(&command.admin_id, &command.admin_pw)
                .await?;
            save_session(&session_file, &session)?;

            if global.json {
                print_json(&session)?;
            } else {
                println!("Saved admin session to {}", session_file.display());
                if let Some(sub) = session.sub.as_deref() {
                    println!("subject: {sub}");
                }
                if let Some(exp) = session.exp {
                    println!("expires_at: {exp}");
                }
                println!("base_url: {}", session.base_url);
            }
        }
        Command::Logout => {
            let config = load_config(&global.config_file)?;
            let active_profile = resolve_active_profile(&global, &config)?;
            let session_file = resolve_session_file(&global, active_profile.as_ref());
            let session = load_session(&session_file).with_context(|| {
                format!(
                    "No saved session found. Run `{}` login first.",
                    program_name()
                )
            })?;
            let base_url = resolve_base_url(
                global.base_url.as_deref(),
                active_profile.as_ref().map(|(_, profile)| profile),
                Some(&session),
            );
            let client = ApiClient::new(base_url, Some(session))?;
            let logout_result = client.logout().await;
            clear_session(&session_file)?;
            logout_result?;

            if global.json {
                print_json(&serde_json::json!({ "status": "ok" }))?;
            } else {
                println!("Logged out and removed {}", session_file.display());
            }
        }
        Command::Session => {
            let config = load_config(&global.config_file)?;
            let active_profile = resolve_active_profile(&global, &config)?;
            let session_file = resolve_session_file(&global, active_profile.as_ref());
            let session = load_session(&session_file).with_context(|| {
                format!(
                    "No saved session found. Run `{}` login first.",
                    program_name()
                )
            })?;
            let base_url = resolve_base_url(
                global.base_url.as_deref(),
                active_profile.as_ref().map(|(_, profile)| profile),
                Some(&session),
            );
            let client = ApiClient::new(base_url, Some(session.clone()))?;
            let snapshot = client.session().await?;

            let mut updated = session;
            updated.apply_snapshot(&snapshot);
            save_session(&session_file, &updated)?;

            if global.json {
                print_json(&snapshot)?;
            } else {
                print_session(&snapshot);
            }
        }
        Command::Codelab(CodelabCommand::Validate { manifest }) => {
            let report = validate_codelab_manifest_bundle(&manifest).await?;
            if global.json {
                print_json(&report)?;
            } else {
                println!("Valid manifest {}", report.manifest.display());
                println!("title: {}", report.title);
                println!("steps: {}", report.steps);
                println!("quizzes: {}", report.quizzes);
                println!("materials: {}", report.materials);
                if let Some(ws) = &report.workspace {
                    println!(
                        "workspace: {} ({} snapshots, {} files, {} skipped)",
                        ws.structure_type, ws.snapshots, ws.files, ws.skipped_files
                    );
                }
                for warning in &report.warnings {
                    println!("warning: {warning}");
                }
            }
        }
        Command::Codelab(command) => {
            let client = load_api_client(&global)?;
            run_codelab_command(&global, &client, command).await?;
        }
        Command::Backup(command) => {
            let config = load_config(&global.config_file)?;
            let active_profile = resolve_active_profile(&global, &config)?;
            let session_file = resolve_session_file(&global, active_profile.as_ref());
            let session = load_session(&session_file).with_context(|| {
                format!(
                    "No saved session found. Run `{}` login first.",
                    program_name()
                )
            })?;
            let base_url = resolve_base_url(
                global.base_url.as_deref(),
                active_profile.as_ref().map(|(_, profile)| profile),
                Some(&session),
            );
            let client = ApiClient::new(base_url, Some(session))?;
            run_backup_command(&global, &client, command).await?;
        }
        Command::Audit(command) => {
            let config = load_config(&global.config_file)?;
            let active_profile = resolve_active_profile(&global, &config)?;
            let session_file = resolve_session_file(&global, active_profile.as_ref());
            let session = load_session(&session_file).with_context(|| {
                format!(
                    "No saved session found. Run `{}` login first.",
                    program_name()
                )
            })?;
            let base_url = resolve_base_url(
                global.base_url.as_deref(),
                active_profile.as_ref().map(|(_, profile)| profile),
                Some(&session),
            );
            let client = ApiClient::new(base_url, Some(session))?;
            run_audit_command(&global, &client, command).await?;
        }
        Command::Workspace(command) => {
            let config = load_config(&global.config_file)?;
            let active_profile = resolve_active_profile(&global, &config)?;
            let session_file = resolve_session_file(&global, active_profile.as_ref());
            let session = load_session(&session_file).with_context(|| {
                format!(
                    "No saved session found. Run `{}` login first.",
                    program_name()
                )
            })?;
            let base_url = resolve_base_url(
                global.base_url.as_deref(),
                active_profile.as_ref().map(|(_, profile)| profile),
                Some(&session),
            );
            let client = ApiClient::new(base_url, Some(session))?;
            run_workspace_command(&global, &client, command).await?;
        }
        Command::Attendee(command) => {
            let (client, session_file, session) = load_api_client_with_session(&global)?;
            run_attendee_command(&global, &client, &session_file, session.as_ref(), command)
                .await?;
        }
        Command::HelpDesk(command) => {
            let client = load_api_client(&global)?;
            run_helpdesk_command(&global, &client, command).await?;
        }
        Command::Feedback(command) => {
            let client = load_api_client(&global)?;
            run_feedback_command(&global, &client, command).await?;
        }
        Command::Materials(command) => {
            let client = load_api_client(&global)?;
            run_material_command(&global, &client, command).await?;
        }
        Command::Quiz(command) => {
            let client = load_api_client(&global)?;
            run_quiz_command(&global, &client, command).await?;
        }
        Command::Submission(command) => {
            let (client, _, session) = load_api_client_with_session(&global)?;
            run_submission_command(&global, &client, session.as_ref(), command).await?;
        }
        Command::Chat(command) => {
            let client = load_api_client(&global)?;
            run_chat_command(&global, &client, command).await?;
        }
        Command::Upload(command) => {
            let client = load_api_client(&global)?;
            run_upload_command(&global, &client, command).await?;
        }
        Command::Inline(command) => {
            let client = load_api_client(&global)?;
            run_inline_command(&global, &client, command).await?;
        }
        Command::Ai(command) => {
            let client = load_api_client(&global)?;
            run_ai_command(&global, &client, command).await?;
        }
    }

    Ok(())
}

async fn run_auth_command(global: &GlobalOptions, command: AuthCommand) -> Result<()> {
    match command {
        AuthCommand::Login(command) => {
            let config = load_config(&global.config_file)?;
            let active_profile = resolve_active_profile(global, &config)?;
            let session_file = resolve_session_file(global, active_profile.as_ref());
            let base_url = resolve_base_url(
                global.base_url.as_deref(),
                active_profile.as_ref().map(|(_, profile)| profile),
                None,
            );
            let client = ApiClient::new(base_url.clone(), None)?;
            let runtime = client.cli_runtime().await?;
            if !runtime.capabilities.browser_auth {
                bail!(
                    "Connected runtime `{}` does not support browser-based CLI authentication",
                    runtime.runtime
                );
            }

            let challenge = client.start_browser_auth().await?;
            let verification_url = format!(
                "{}/{}",
                base_url,
                challenge.verification_path.trim_start_matches('/')
            );

            if !command.no_open {
                if let Err(error) = open_browser(&verification_url) {
                    eprintln!("Failed to open browser automatically: {error}");
                    eprintln!("Open this URL manually: {verification_url}");
                }
            } else if !global.json {
                println!("Open this URL in your browser:");
                println!("{verification_url}");
            }

            let deadline = challenge.expires_at_epoch;
            loop {
                let poll = client
                    .poll_browser_auth(&challenge.request_id, &challenge.poll_token)
                    .await?;

                match poll.status.as_str() {
                    "approved" => {
                        let session = client
                            .exchange_browser_auth(&challenge.request_id, &challenge.poll_token)
                            .await?;
                        save_session(&session_file, &session)?;

                        if global.json {
                            print_json(&session)?;
                        } else {
                            println!(
                                "Authenticated and saved session to {}",
                                session_file.display()
                            );
                            println!("base_url: {}", session.base_url);
                            if let Some(sub) = session.sub.as_deref() {
                                println!("subject: {sub}");
                            }
                            if let Some(exp) = session.exp {
                                println!("expires_at: {exp}");
                            }
                        }
                        return Ok(());
                    }
                    "pending" => {
                        let now = now_epoch_seconds() as i64;
                        if now >= deadline {
                            bail!("CLI auth request expired before approval");
                        }
                        tokio::time::sleep(Duration::from_secs(
                            challenge.poll_interval_seconds.max(1),
                        ))
                        .await;
                    }
                    "expired" => bail!("CLI auth request expired"),
                    "consumed" => bail!("CLI auth request was already exchanged"),
                    other => bail!("Unexpected CLI auth state: {other}"),
                }
            }
        }
        AuthCommand::Logout => {
            let config = load_config(&global.config_file)?;
            let active_profile = resolve_active_profile(global, &config)?;
            let session_file = resolve_session_file(global, active_profile.as_ref());
            if !session_file.exists() {
                if global.json {
                    print_json(&serde_json::json!({ "status": "ok", "authenticated": false }))?;
                } else {
                    println!("No saved session at {}", session_file.display());
                }
                return Ok(());
            }

            let session = load_session(&session_file).with_context(|| {
                format!(
                    "No saved session found. Run `{}` auth login first.",
                    program_name()
                )
            })?;
            let base_url = resolve_base_url(
                global.base_url.as_deref(),
                active_profile.as_ref().map(|(_, profile)| profile),
                Some(&session),
            );
            let client = ApiClient::new(base_url, Some(session))?;
            let logout_result = client.logout().await;
            clear_session(&session_file)?;
            logout_result?;

            if global.json {
                print_json(&serde_json::json!({ "status": "ok" }))?;
            } else {
                println!("Logged out and removed {}", session_file.display());
            }
        }
        AuthCommand::Status => {
            let status = build_auth_status(global).await?;
            if global.json {
                print_json(&status)?;
            } else {
                print_auth_status(&status);
            }
        }
    }

    Ok(())
}

async fn run_init_command(global: &GlobalOptions, _command: InitCommand) -> Result<()> {
    ensure_interactive_terminal("`oc init`")?;

    println!("Open Codelabs interactive setup");
    println!("Use arrows to move, Space to toggle multi-select items, and Enter to continue.\n");

    let mode = prompt_select(
        "Choose how you want to get started",
        &[
            "Start a local stack on this machine",
            "Connect to an existing Open Codelabs server",
        ],
        0,
    )?;

    match mode {
        0 => {
            let run_command = prompt_run_command(default_run_command(), true)?;
            let backend_url = format!("http://localhost:{}", run_command.backend_port);
            run_run_command(global, run_command)?;

            let next_steps = prompt_multi_select(
                "Choose what to do next",
                &[
                    "Save this local stack as a reusable profile",
                    "Open browser-based admin authentication now",
                ],
                &[true, true],
            )?;

            if next_steps.contains(&0) {
                let profile_name = prompt_line("Profile name", Some("local"))?;
                let (_, became_current) = save_connection_profile(
                    &global.config_file,
                    &profile_name,
                    &backend_url,
                    RuntimePreference::Backend,
                    true,
                )?;
                println!(
                    "Saved profile `{profile_name}` to {}",
                    global.config_file.display()
                );
                if became_current {
                    println!("current_profile: {profile_name}");
                }
            }

            if next_steps.contains(&1) {
                run_auth_command(global, AuthCommand::Login(AuthLoginCommand::default())).await?;
            } else {
                println!("Next step: `oc auth login`");
            }
        }
        1 => {
            let (name, url, runtime, activate) =
                prompt_connect_add(None, None, RuntimePreference::Backend, true)?;
            run_connect_command(
                global,
                ConnectCommand::Add {
                    name,
                    url,
                    runtime,
                    activate,
                },
            )
            .await?;

            if matches!(
                runtime,
                RuntimePreference::Auto | RuntimePreference::Backend
            ) {
                let next_steps = prompt_multi_select(
                    "Choose what to do next",
                    &[
                        "Check the current connection status now",
                        "Open browser-based admin authentication now",
                    ],
                    &[true, true],
                )?;

                if next_steps.contains(&0) {
                    run_connect_command(global, ConnectCommand::Status).await?;
                }

                if next_steps.contains(&1) {
                    run_auth_command(global, AuthCommand::Login(AuthLoginCommand::default()))
                        .await?;
                } else {
                    println!("Next step: `oc auth login`");
                }
            } else {
                let next_steps = prompt_multi_select(
                    "Choose what to do next",
                    &["Check the current connection status now"],
                    &[true],
                )?;
                if next_steps.contains(&0) {
                    run_connect_command(global, ConnectCommand::Status).await?;
                }
                println!(
                    "This runtime usually relies on frontend-managed authentication. Skip `oc auth login` unless the connected backend explicitly supports CLI auth."
                );
            }
        }
        _ => unreachable!("invalid setup mode"),
    }

    Ok(())
}

async fn run_admin_command(global: &GlobalOptions, command: AdminCommand) -> Result<()> {
    let config = load_config(&global.config_file)?;
    let active_profile = resolve_active_profile(global, &config)?;
    let session_file = resolve_session_file(global, active_profile.as_ref());
    let session = load_session(&session_file).with_context(|| {
        format!(
            "No saved session found. Run `{}` auth login first.",
            program_name()
        )
    })?;
    let base_url = resolve_base_url(
        global.base_url.as_deref(),
        active_profile.as_ref().map(|(_, profile)| profile),
        Some(&session),
    );
    let client = ApiClient::new(base_url, Some(session))?;

    match command {
        AdminCommand::Settings {
            gemini_api_key,
            admin_password,
        } => {
            let encrypted = if gemini_api_key.is_empty() {
                String::new()
            } else {
                let password = admin_password
                    .or_else(|| env::var("OPEN_CODELABS_ADMIN_PW").ok())
                    .ok_or_else(|| {
                        anyhow!(
                            "Missing admin password. Use --admin-password or OPEN_CODELABS_ADMIN_PW to encrypt the key."
                        )
                    })?;
                encrypt_with_password(&gemini_api_key, &password)
                    .map_err(|error| anyhow!("Failed to encrypt Gemini API key: {error}"))?
            };
            client.save_admin_settings(&encrypted).await?;

            if global.json {
                print_json(&serde_json::json!({ "status": "ok" }))?;
            } else if gemini_api_key.is_empty() {
                println!("Cleared Gemini API key");
            } else {
                println!("Updated Gemini API key");
            }
        }
        AdminCommand::Updates => {
            let updates = client.check_updates().await?;
            if global.json {
                print_json(&updates)?;
            } else {
                print_updates_summary(&updates);
            }
        }
    }

    Ok(())
}

async fn run_codelab_command(
    global: &GlobalOptions,
    client: &ApiClient,
    command: CodelabCommand,
) -> Result<()> {
    match command {
        CodelabCommand::List => {
            let codelabs = client.list_codelabs().await?;
            if global.json {
                print_json(&codelabs)?;
            } else {
                print_codelab_list(&codelabs);
            }
        }
        CodelabCommand::Reference => {
            let reference = client.reference_codelabs().await?;
            if global.json {
                print_json(&serde_json::json!({ "content": reference }))?;
            } else {
                println!("{reference}");
            }
        }
        CodelabCommand::Get { id } => {
            let (codelab, steps) = client.get_codelab(&id).await?;
            if global.json {
                print_json(&serde_json::json!({
                    "codelab": codelab,
                    "steps": steps,
                }))?;
            } else {
                print_codelab_detail(&codelab, &steps);
            }
        }
        CodelabCommand::Create(command) => {
            let payload = build_codelab_payload(command).await?;
            let codelab = client.create_codelab(&payload).await?;

            if global.json {
                print_json(&codelab)?;
            } else {
                println!("Created codelab {}", codelab.id);
                println!("title: {}", codelab.title);
                println!("author: {}", codelab.author);
            }
        }
        CodelabCommand::Update { id, command } => {
            let payload = build_codelab_payload(command).await?;
            let codelab = client.update_codelab(&id, &payload).await?;
            if global.json {
                print_json(&codelab)?;
            } else {
                println!("Updated codelab {}", codelab.id);
                println!("title: {}", codelab.title);
                println!("author: {}", codelab.author);
            }
        }
        CodelabCommand::Delete { id } => {
            client.delete_codelab(&id).await?;
            if global.json {
                print_json(&serde_json::json!({ "status": "ok", "codelab_id": id }))?;
            } else {
                println!("Deleted codelab {id}");
            }
        }
        CodelabCommand::Copy { id } => {
            let codelab = client.copy_codelab(&id).await?;
            if global.json {
                print_json(&codelab)?;
            } else {
                println!("Copied codelab {} to {}", id, codelab.id);
                println!("title: {}", codelab.title);
            }
        }
        CodelabCommand::Export { id, output } => {
            let archive = client.export_codelab(&id).await?;
            let output = output.unwrap_or_else(|| PathBuf::from(format!("codelab_{id}.zip")));
            tokio::fs::write(&output, archive)
                .await
                .with_context(|| format!("Failed to write {}", output.display()))?;

            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "output": output,
                }))?;
            } else {
                println!("Exported codelab {id} to {}", output.display());
            }
        }
        CodelabCommand::Import { file } => {
            let codelab = client.import_codelab(&file).await?;
            if global.json {
                print_json(&codelab)?;
            } else {
                println!("Imported codelab {}", codelab.id);
                println!("title: {}", codelab.title);
            }
        }
        CodelabCommand::Pull { id, output, format } => {
            let (codelab, steps) = client.get_codelab(&id).await?;
            let quizzes = client.get_quizzes(&id).await?;
            let materials = client.get_materials(&id).await?;
            let output_dir = output.unwrap_or_else(|| PathBuf::from(format!("codelab-{id}")));
            let manifest_path = write_codelab_manifest_bundle(
                &output_dir,
                format,
                &codelab,
                &steps,
                &quizzes,
                &materials,
                client,
            )
            .await?;

            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "codelab_id": codelab.id,
                    "output_dir": output_dir,
                    "manifest": manifest_path,
                    "steps": steps.len(),
                    "quizzes": quizzes.len(),
                    "materials": materials.len(),
                }))?;
            } else {
                println!("Wrote codelab {} to {}", codelab.id, output_dir.display());
                println!("manifest: {}", manifest_path.display());
                println!("steps: {}", steps.len());
                println!("quizzes: {}", quizzes.len());
                println!("materials: {}", materials.len());
            }
        }
        CodelabCommand::Validate { .. } => {
            unreachable!("codelab validate is handled offline before creating an API client")
        }
        CodelabCommand::Push {
            manifest,
            id,
            upsert_by_title,
            write_id,
            dry_run,
            skip_workspace,
        } => {
            let summary = push_codelab_manifest(
                client,
                &PushManifestOptions {
                    manifest,
                    id,
                    upsert_by_title,
                    write_id,
                    dry_run,
                    skip_workspace,
                },
            )
            .await?;

            if global.json {
                print_json(&summary)?;
            } else if summary.dry_run {
                let target = summary.codelab_id.as_deref().unwrap_or("<new>");
                println!(
                    "Dry run: would {} codelab {} from {}",
                    summary.operation,
                    target,
                    summary.manifest.display()
                );
                println!("steps: {}", summary.steps);
                println!("quizzes: {}", summary.quizzes);
                println!("materials: {}", summary.materials);
                if summary.workspace_snapshots > 0 {
                    println!("workspace_snapshots: {}", summary.workspace_snapshots);
                }
            } else {
                let codelab_id = summary.codelab_id.as_deref().unwrap_or("");
                println!(
                    "{} codelab {}",
                    capitalize_first(&summary.operation),
                    codelab_id
                );
                println!("manifest: {}", summary.manifest.display());
                println!("steps: {}", summary.steps);
                println!("quizzes: {}", summary.quizzes);
                println!("materials: {}", summary.materials);
                if summary.workspace_synced {
                    println!("workspace_snapshots: {}", summary.workspace_snapshots);
                }
                if summary.wrote_id {
                    println!("wrote_id: true");
                }
            }
        }
        CodelabCommand::Status { id } => {
            let status = fetch_codelab_status(client, &id).await?;
            if global.json {
                print_json(&status)?;
            } else {
                println!("Codelab: {} ({})", status.title, status.codelab_id);
                println!("public: {}", status.is_public);
                println!("steps: {}", status.steps_total);
                println!(
                    "attendees: {}/{} completed ({:.1}%)",
                    status.attendees_completed, status.attendees_total, status.completion_rate_pct
                );
                println!(
                    "help_requests: {} open, {} resolved",
                    status.help_requests_open, status.help_requests_resolved
                );
                println!("submissions: {}", status.submissions_total);
                println!(
                    "quizzes: {} | materials: {}",
                    status.quizzes_total, status.materials_total
                );
                if let (Some(diff), Some(sat)) = (status.avg_difficulty, status.avg_satisfaction) {
                    println!(
                        "feedback: {} (avg difficulty {:.2}/5, avg satisfaction {:.2}/5)",
                        status.feedback_total, diff, sat
                    );
                } else {
                    println!("feedback: {}", status.feedback_total);
                }
                if let Some(ws) = &status.workspace_structure {
                    println!("workspace: {ws}");
                }
            }
        }
        CodelabCommand::PushSteps { id, file } => {
            let payload = load_steps_payload(&file).await?;
            client.push_steps(&id, &payload).await?;
            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "codelab_id": id,
                    "steps": payload.steps.len(),
                }))?;
            } else {
                println!("Updated {} steps for codelab {id}", payload.steps.len());
            }
        }
    }
    Ok(())
}

async fn build_codelab_payload(command: CreateCodelabCommand) -> Result<CreateCodelab> {
    let guide_markdown = match command.guide_file {
        Some(path) => Some(
            tokio::fs::read_to_string(&path)
                .await
                .with_context(|| format!("Failed to read {}", path.display()))?,
        ),
        None => None,
    };

    Ok(CreateCodelab {
        title: command.title,
        description: command.description,
        author: command.author,
        is_public: Some(command.is_public),
        quiz_enabled: Some(command.quiz_enabled),
        require_quiz: Some(command.require_quiz),
        require_feedback: Some(command.require_feedback),
        require_submission: Some(command.require_submission),
        guide_markdown,
    })
}

async fn create_codelab_payload_from_manifest(
    manifest: &CodelabManifest,
    manifest_path: &Path,
) -> Result<CreateCodelab> {
    let guide_markdown = match manifest.guide_markdown.as_deref() {
        Some(relative) => {
            let path = resolve_manifest_relative_path(manifest_path, relative);
            Some(
                tokio::fs::read_to_string(&path)
                    .await
                    .with_context(|| format!("Failed to read {}", path.display()))?,
            )
        }
        None => None,
    };

    Ok(CreateCodelab {
        title: manifest.title.clone(),
        description: manifest.description.clone(),
        author: manifest.author.clone(),
        is_public: Some(manifest.is_public),
        quiz_enabled: Some(manifest.quiz_enabled),
        require_quiz: Some(manifest.require_quiz),
        require_feedback: Some(manifest.require_feedback),
        require_submission: Some(manifest.require_submission),
        guide_markdown,
    })
}

async fn create_steps_payload_from_manifest(
    manifest: &CodelabManifest,
    manifest_path: &Path,
) -> Result<UpdateStepsPayload> {
    let mut steps = Vec::with_capacity(manifest.steps.len());
    for step in &manifest.steps {
        let path = resolve_manifest_relative_path(manifest_path, &step.file);
        let content_markdown = tokio::fs::read_to_string(&path)
            .await
            .with_context(|| format!("Failed to read {}", path.display()))?;
        steps.push(CreateStep {
            id: step.id.clone(),
            title: step.title.clone(),
            content_markdown,
        });
    }

    Ok(UpdateStepsPayload { steps })
}

async fn sync_manifest_quizzes(
    client: &ApiClient,
    codelab_id: &str,
    quizzes: &[CreateQuiz],
) -> Result<()> {
    if quizzes.is_empty() {
        return Ok(());
    }
    client.update_quizzes(codelab_id, quizzes).await
}

async fn sync_manifest_materials(
    client: &ApiClient,
    codelab_id: &str,
    materials: &[CodelabManifestMaterial],
    manifest_path: &Path,
) -> Result<()> {
    let existing = client.get_materials(codelab_id).await?;
    for material in existing {
        client.delete_material(codelab_id, &material.id).await?;
    }

    for material in materials {
        let payload = match material.material_type.as_str() {
            "link" => CreateMaterial {
                title: material.title.clone(),
                material_type: "link".to_string(),
                link_url: Some(material.url.clone().ok_or_else(|| {
                    anyhow!("Link material `{}` is missing `url`", material.title)
                })?),
                file_path: None,
            },
            "file" => {
                let relative_path = material.file.clone().ok_or_else(|| {
                    anyhow!("File material `{}` is missing `file`", material.title)
                })?;
                let source_path = resolve_manifest_relative_path(manifest_path, &relative_path);
                let uploaded = client.upload_material(&source_path).await?;
                CreateMaterial {
                    title: material.title.clone(),
                    material_type: "file".to_string(),
                    link_url: None,
                    file_path: Some(uploaded.url),
                }
            }
            other => bail!(
                "Material `{}` uses unsupported type `{other}`. Use `link` or `file`.",
                material.title
            ),
        };
        client.add_material(codelab_id, &payload).await?;
    }

    Ok(())
}

async fn load_codelab_manifest(path: &Path) -> Result<CodelabManifest> {
    let raw = tokio::fs::read_to_string(path)
        .await
        .with_context(|| format!("Failed to read {}", path.display()))?;

    let manifest = match path.extension().and_then(|value| value.to_str()) {
        Some("json") => serde_json::from_str(&raw)
            .with_context(|| format!("Failed to parse JSON from {}", path.display()))?,
        Some("yaml") | Some("yml") => serde_norway::from_str(&raw)
            .with_context(|| format!("Failed to parse YAML from {}", path.display()))?,
        _ => bail!(
            "Unsupported manifest format for {}. Use .yaml, .yml, or .json.",
            path.display()
        ),
    };

    validate_codelab_manifest(&manifest, path)?;
    Ok(manifest)
}

fn validate_codelab_manifest(manifest: &CodelabManifest, path: &Path) -> Result<()> {
    if manifest.version != 1 {
        bail!(
            "Unsupported manifest version {} in {}. Expected version 1.",
            manifest.version,
            path.display()
        );
    }
    if manifest.title.trim().is_empty() {
        bail!("Manifest {} is missing a title.", path.display());
    }
    if manifest.description.trim().is_empty() {
        bail!("Manifest {} is missing a description.", path.display());
    }
    if manifest.author.trim().is_empty() {
        bail!("Manifest {} is missing an author.", path.display());
    }
    for step in &manifest.steps {
        if step.title.trim().is_empty() {
            bail!(
                "Manifest {} contains a step with an empty title.",
                path.display()
            );
        }
        if step.file.trim().is_empty() {
            bail!(
                "Manifest {} contains a step with an empty file path.",
                path.display()
            );
        }
    }
    for quiz in &manifest.quizzes {
        if quiz.question.trim().is_empty() {
            bail!(
                "Manifest {} contains a quiz with an empty question.",
                path.display()
            );
        }
    }
    for material in &manifest.materials {
        if material.title.trim().is_empty() {
            bail!(
                "Manifest {} contains a material with an empty title.",
                path.display()
            );
        }
        match material.material_type.as_str() {
            "link" => {
                if material.url.as_deref().map_or(true, str::is_empty) {
                    bail!(
                        "Manifest {} contains a link material without `url`.",
                        path.display()
                    );
                }
            }
            "file" => {
                if material.file.as_deref().map_or(true, str::is_empty) {
                    bail!(
                        "Manifest {} contains a file material without `file`.",
                        path.display()
                    );
                }
            }
            other => {
                bail!(
                    "Manifest {} contains unsupported material type `{other}`.",
                    path.display()
                );
            }
        }
    }
    if let Some(workspace) = &manifest.workspace {
        if workspace.structure_type != "folder" && workspace.structure_type != "branch" {
            bail!(
                "Manifest {} uses unsupported workspace structure_type `{}`. Use `folder` or `branch`.",
                path.display(),
                workspace.structure_type
            );
        }
        let has_starter = workspace
            .starter_dir
            .as_deref()
            .is_some_and(|v| !v.trim().is_empty());
        let has_final = workspace
            .final_dir
            .as_deref()
            .is_some_and(|v| !v.trim().is_empty());
        if !has_starter && !has_final && workspace.snapshots.is_empty() {
            bail!(
                "Manifest {} has a `workspace` section without `starter_dir`, `final_dir`, or `snapshots`.",
                path.display()
            );
        }
        for snapshot in &workspace.snapshots {
            if snapshot.step_number < 1 {
                bail!(
                    "Manifest {} contains a workspace snapshot with step_number < 1.",
                    path.display()
                );
            }
            if snapshot.snapshot_type != "start" && snapshot.snapshot_type != "end" {
                bail!(
                    "Manifest {} contains workspace snapshot type `{}`. Use `start` or `end`.",
                    path.display(),
                    snapshot.snapshot_type
                );
            }
            if snapshot.dir.trim().is_empty() {
                bail!(
                    "Manifest {} contains a workspace snapshot with an empty `dir`.",
                    path.display()
                );
            }
        }
    }
    Ok(())
}

async fn write_codelab_manifest_bundle(
    output_dir: &Path,
    format: ManifestFormat,
    codelab: &Codelab,
    steps: &[Step],
    quizzes: &[Quiz],
    materials: &[Material],
    client: &ApiClient,
) -> Result<PathBuf> {
    ensure_manifest_output_dir(output_dir)?;
    tokio::fs::create_dir_all(output_dir)
        .await
        .with_context(|| format!("Failed to create {}", output_dir.display()))?;

    let guide_path = if let Some(guide_markdown) = codelab.guide_markdown.as_deref() {
        let guide_path = output_dir.join("guide.md");
        tokio::fs::write(&guide_path, guide_markdown)
            .await
            .with_context(|| format!("Failed to write {}", guide_path.display()))?;
        Some("guide.md".to_string())
    } else {
        None
    };

    let steps_dir = output_dir.join("steps");
    if !steps.is_empty() {
        tokio::fs::create_dir_all(&steps_dir)
            .await
            .with_context(|| format!("Failed to create {}", steps_dir.display()))?;
    }

    let mut manifest_steps = Vec::with_capacity(steps.len());
    for step in steps {
        let file_name = format!(
            "{:02}_{}.md",
            step.step_number,
            sanitize_manifest_filename(&step.title)
        );
        let relative = Path::new("steps").join(&file_name);
        let output_path = output_dir.join(&relative);
        tokio::fs::write(&output_path, &step.content_markdown)
            .await
            .with_context(|| format!("Failed to write {}", output_path.display()))?;
        manifest_steps.push(CodelabManifestStep {
            id: Some(step.id.clone()),
            title: step.title.clone(),
            file: normalize_manifest_relative_path(&relative),
            duration: None,
        });
    }
    let manifest_quizzes = build_manifest_quizzes(quizzes)?;
    let manifest_materials = write_manifest_material_assets(output_dir, materials, client).await?;

    let manifest = CodelabManifest {
        version: 1,
        id: Some(codelab.id.clone()),
        title: codelab.title.clone(),
        description: codelab.description.clone(),
        author: codelab.author.clone(),
        is_public: codelab.is_public != 0,
        quiz_enabled: codelab.quiz_enabled != 0,
        require_quiz: codelab.require_quiz != 0,
        require_feedback: codelab.require_feedback != 0,
        require_submission: codelab.require_submission != 0,
        guide_markdown: guide_path,
        steps: manifest_steps,
        quizzes: manifest_quizzes,
        materials: manifest_materials,
        workspace: None,
    };

    let manifest_path = output_dir.join(format.default_manifest_name());
    write_codelab_manifest(&manifest_path, &manifest).await?;
    Ok(manifest_path)
}

async fn write_codelab_manifest(path: &Path, manifest: &CodelabManifest) -> Result<()> {
    let raw = match path.extension().and_then(|value| value.to_str()) {
        Some("json") => serde_json::to_string_pretty(manifest)
            .context("Failed to serialize codelab manifest as JSON")?,
        Some("yaml") | Some("yml") => serde_norway::to_string(manifest)
            .context("Failed to serialize codelab manifest as YAML")?,
        _ => bail!(
            "Unsupported manifest format for {}. Use .yaml, .yml, or .json.",
            path.display()
        ),
    };

    tokio::fs::write(path, raw)
        .await
        .with_context(|| format!("Failed to write {}", path.display()))?;
    Ok(())
}

fn build_manifest_quizzes(quizzes: &[Quiz]) -> Result<Vec<CreateQuiz>> {
    let mut manifest_quizzes = Vec::with_capacity(quizzes.len());
    for quiz in quizzes {
        let options = serde_json::from_str::<Vec<String>>(&quiz.options)
            .with_context(|| format!("Failed to parse quiz options for {}", quiz.id))?;
        let correct_answers = quiz
            .correct_answers
            .as_deref()
            .map(|raw| serde_json::from_str::<Vec<i32>>(raw))
            .transpose()
            .with_context(|| format!("Failed to parse quiz correct answers for {}", quiz.id))?;
        manifest_quizzes.push(CreateQuiz {
            question: quiz.question.clone(),
            quiz_type: quiz.quiz_type.clone(),
            options,
            correct_answer: quiz.correct_answer,
            correct_answers,
        });
    }
    Ok(manifest_quizzes)
}

async fn write_manifest_material_assets(
    output_dir: &Path,
    materials: &[Material],
    client: &ApiClient,
) -> Result<Vec<CodelabManifestMaterial>> {
    let mut manifest_materials = Vec::with_capacity(materials.len());
    if materials
        .iter()
        .any(|material| material.material_type == "file" && material.file_path.is_some())
    {
        let materials_dir = output_dir.join("materials");
        tokio::fs::create_dir_all(&materials_dir)
            .await
            .with_context(|| format!("Failed to create {}", materials_dir.display()))?;
    }

    for (index, material) in materials.iter().enumerate() {
        match material.material_type.as_str() {
            "link" => {
                manifest_materials.push(CodelabManifestMaterial {
                    title: material.title.clone(),
                    material_type: "link".to_string(),
                    url: material.link_url.clone(),
                    file: None,
                });
            }
            "file" => {
                let source_path = material.file_path.as_deref().ok_or_else(|| {
                    anyhow!("Material `{}` is missing a file path", material.title)
                })?;
                let file_name = manifest_material_file_name(material, index);
                let relative = Path::new("materials").join(file_name);
                let output_path = output_dir.join(&relative);
                let bytes = client.download_asset(source_path).await?;
                tokio::fs::write(&output_path, bytes)
                    .await
                    .with_context(|| format!("Failed to write {}", output_path.display()))?;
                manifest_materials.push(CodelabManifestMaterial {
                    title: material.title.clone(),
                    material_type: "file".to_string(),
                    url: None,
                    file: Some(normalize_manifest_relative_path(&relative)),
                });
            }
            other => {
                bail!(
                    "Material `{}` uses unsupported type `{other}`.",
                    material.title
                );
            }
        }
    }

    Ok(manifest_materials)
}

fn manifest_material_file_name(material: &Material, index: usize) -> String {
    let fallback = format!("{:02}_material", index + 1);
    let source_name = material
        .file_path
        .as_deref()
        .and_then(|path| Path::new(path).file_name())
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty());

    let source_name = source_name.unwrap_or(&fallback);
    let extension = Path::new(source_name)
        .extension()
        .and_then(|ext| ext.to_str())
        .filter(|ext| !ext.trim().is_empty());
    let stem = Path::new(source_name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.trim().is_empty())
        .unwrap_or(source_name);

    let sanitized = sanitize_manifest_filename(stem);
    match extension {
        Some(ext) => format!("{:02}_{}.{}", index + 1, sanitized, ext),
        None => format!("{:02}_{}", index + 1, sanitized),
    }
}

fn ensure_manifest_output_dir(output_dir: &Path) -> Result<()> {
    if !output_dir.exists() {
        return Ok(());
    }

    let mut entries = output_dir
        .read_dir()
        .with_context(|| format!("Failed to read {}", output_dir.display()))?;
    if entries.next().is_some() {
        bail!(
            "Output directory {} already exists and is not empty.",
            output_dir.display()
        );
    }
    Ok(())
}

fn resolve_manifest_path(path: &Path) -> Result<PathBuf> {
    if path.is_file() {
        return Ok(path.to_path_buf());
    }
    if path.is_dir() {
        for candidate in ["codelab.yaml", "codelab.yml", "codelab.json"] {
            let candidate_path = path.join(candidate);
            if candidate_path.is_file() {
                return Ok(candidate_path);
            }
        }
        bail!(
            "No codelab manifest found in {}. Expected codelab.yaml, codelab.yml, or codelab.json.",
            path.display()
        );
    }
    if path.extension().is_some() {
        bail!("Manifest file {} does not exist.", path.display());
    }
    bail!(
        "Manifest path {} does not exist. Pass a manifest file or a directory containing codelab.yaml.",
        path.display()
    )
}

fn resolve_manifest_relative_path(manifest_path: &Path, relative: &str) -> PathBuf {
    manifest_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(relative)
}

fn normalize_manifest_relative_path(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn sanitize_manifest_filename(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if ch == '-' || ch == '_' || ch.is_whitespace() || ch == '/' || ch == '\\' {
            if !out.is_empty() && !out.ends_with('_') {
                out.push('_');
            }
        }
    }
    let trimmed = out.trim_end_matches('_');
    if trimmed.is_empty() {
        "step".to_string()
    } else {
        trimmed.to_string()
    }
}

fn capitalize_first(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[derive(Debug, Clone)]
pub(crate) struct PushManifestOptions {
    pub manifest: PathBuf,
    pub id: Option<String>,
    pub upsert_by_title: bool,
    pub write_id: bool,
    pub dry_run: bool,
    pub skip_workspace: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct PushManifestSummary {
    pub status: String,
    pub dry_run: bool,
    pub operation: String,
    pub codelab_id: Option<String>,
    pub manifest: PathBuf,
    pub steps: usize,
    pub quizzes: usize,
    pub materials: usize,
    pub workspace_synced: bool,
    pub workspace_snapshots: usize,
    pub wrote_id: bool,
}

#[derive(Debug, Serialize)]
struct WorkspaceValidationSummary {
    structure_type: String,
    snapshots: usize,
    files: usize,
    skipped_files: usize,
}

#[derive(Debug, Serialize)]
struct ManifestValidationReport {
    status: String,
    manifest: PathBuf,
    title: String,
    steps: usize,
    quizzes: usize,
    materials: usize,
    workspace: Option<WorkspaceValidationSummary>,
    warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
struct CodelabStatusSummary {
    codelab_id: String,
    title: String,
    is_public: bool,
    steps_total: usize,
    attendees_total: usize,
    attendees_completed: usize,
    completion_rate_pct: f64,
    help_requests_open: usize,
    help_requests_resolved: usize,
    submissions_total: usize,
    quizzes_total: usize,
    materials_total: usize,
    feedback_total: usize,
    avg_difficulty: Option<f64>,
    avg_satisfaction: Option<f64>,
    workspace_structure: Option<String>,
}

#[derive(Debug)]
struct DirectoryScanResult {
    files: Vec<WorkspaceFile>,
    skipped_files: usize,
}

#[derive(Debug, Clone)]
struct WorkspaceSnapshotSpec {
    step_number: i32,
    snapshot_type: String,
    files: Vec<WorkspaceFile>,
    skipped_files: usize,
}

#[derive(Debug, Serialize)]
struct WorkspaceSyncSummary {
    status: String,
    codelab_id: String,
    structure_type: String,
    workspace_created: bool,
    snapshots_synced: usize,
    files_synced: usize,
    skipped_files: usize,
    snapshot_names: Vec<String>,
}

const DEFAULT_WORKSPACE_EXCLUDES: &[&str] = &[
    ".git",
    "node_modules",
    ".venv",
    "venv",
    "__pycache__",
    "target",
    "dist",
    "build",
    ".svelte-kit",
    ".next",
    ".DS_Store",
    "Thumbs.db",
    ".env",
    ".env.local",
    ".env.development",
    ".env.production",
    ".idea",
    ".vscode",
];

const MAX_WORKSPACE_FILE_BYTES: u64 = 2 * 1024 * 1024;

fn matches_exclude_pattern(rel_posix: &str, name: &str, pattern: &str) -> bool {
    let trimmed = pattern.trim().trim_matches('/');
    if trimmed.is_empty() {
        return false;
    }
    if let Some(suffix) = trimmed.strip_prefix('*') {
        return name.ends_with(suffix) || rel_posix.ends_with(suffix);
    }
    if let Some(prefix) = trimmed.strip_suffix('*') {
        return name.starts_with(prefix) || rel_posix.starts_with(prefix);
    }
    if trimmed.contains('/') {
        rel_posix == trimmed || rel_posix.starts_with(&format!("{trimmed}/"))
    } else {
        name == trimmed
    }
}

fn should_exclude_entry(rel_posix: &str, name: &str, extra_excludes: &[String]) -> bool {
    if DEFAULT_WORKSPACE_EXCLUDES.contains(&name) {
        return true;
    }
    extra_excludes
        .iter()
        .any(|pattern| matches_exclude_pattern(rel_posix, name, pattern))
}

fn load_workspace_files_from_dir(
    dir: &Path,
    extra_excludes: &[String],
) -> Result<DirectoryScanResult> {
    if !dir.exists() {
        bail!("Workspace directory {} does not exist.", dir.display());
    }
    if !dir.is_dir() {
        bail!("Workspace path {} is not a directory.", dir.display());
    }

    fn walk_dir(
        root: &Path,
        current: &Path,
        extra_excludes: &[String],
        files: &mut Vec<WorkspaceFile>,
        skipped_files: &mut usize,
    ) -> Result<()> {
        let mut entries = fs::read_dir(current)
            .with_context(|| format!("Failed to read directory {}", current.display()))?
            .collect::<std::result::Result<Vec<_>, _>>()
            .with_context(|| format!("Failed to iterate directory {}", current.display()))?;
        entries.sort_by_key(|entry| entry.file_name());

        for entry in entries {
            let file_type = entry
                .file_type()
                .with_context(|| format!("Failed to inspect {}", entry.path().display()))?;
            if file_type.is_symlink() {
                *skipped_files += 1;
                continue;
            }
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .with_context(|| format!("Failed to strip prefix for {}", path.display()))?;
            let rel_posix = normalize_manifest_relative_path(rel);
            let name = entry.file_name().to_string_lossy().to_string();

            if should_exclude_entry(&rel_posix, &name, extra_excludes) {
                continue;
            }

            if file_type.is_dir() {
                walk_dir(root, &path, extra_excludes, files, skipped_files)?;
                continue;
            }

            if !file_type.is_file() {
                *skipped_files += 1;
                continue;
            }

            let metadata = entry
                .metadata()
                .with_context(|| format!("Failed to read metadata for {}", path.display()))?;
            if metadata.len() > MAX_WORKSPACE_FILE_BYTES {
                *skipped_files += 1;
                continue;
            }

            let bytes = fs::read(&path)
                .with_context(|| format!("Failed to read file {}", path.display()))?;
            match String::from_utf8(bytes) {
                Ok(content) => files.push(WorkspaceFile {
                    path: rel_posix,
                    content,
                }),
                Err(_) => {
                    *skipped_files += 1;
                }
            }
        }
        Ok(())
    }

    let mut files = Vec::new();
    let mut skipped_files = 0usize;
    walk_dir(dir, dir, extra_excludes, &mut files, &mut skipped_files)?;
    Ok(DirectoryScanResult {
        files,
        skipped_files,
    })
}

async fn load_workspace_update_from_dir(
    dir: &Path,
    extra_excludes: &[String],
    delete_path: Option<&Path>,
    commit_message: Option<String>,
) -> Result<UpdateWorkspaceFilesRequest> {
    let scan = load_workspace_files_from_dir(dir, extra_excludes)?;
    let delete_files = match delete_path {
        Some(path) => Some(load_delete_files(path).await?),
        None => None,
    };
    Ok(UpdateWorkspaceFilesRequest {
        files: scan.files,
        delete_files,
        commit_message,
    })
}

fn plan_manifest_workspace_snapshots(
    manifest: &CodelabManifest,
    manifest_path: &Path,
) -> Result<Option<(String, Vec<WorkspaceSnapshotSpec>)>> {
    let Some(workspace) = &manifest.workspace else {
        return Ok(None);
    };

    let mut specs = Vec::new();
    if !workspace.snapshots.is_empty() {
        for snapshot in &workspace.snapshots {
            let dir_path = resolve_manifest_relative_path(manifest_path, &snapshot.dir);
            let scan = load_workspace_files_from_dir(&dir_path, &workspace.exclude)?;
            specs.push(WorkspaceSnapshotSpec {
                step_number: snapshot.step_number,
                snapshot_type: snapshot.snapshot_type.clone(),
                files: scan.files,
                skipped_files: scan.skipped_files,
            });
        }
    } else {
        if let Some(starter_dir) = workspace.starter_dir.as_deref() {
            let dir_path = resolve_manifest_relative_path(manifest_path, starter_dir);
            let scan = load_workspace_files_from_dir(&dir_path, &workspace.exclude)?;
            specs.push(WorkspaceSnapshotSpec {
                step_number: 1,
                snapshot_type: "start".to_string(),
                files: scan.files,
                skipped_files: scan.skipped_files,
            });
        }
        if let Some(final_dir) = workspace.final_dir.as_deref() {
            let dir_path = resolve_manifest_relative_path(manifest_path, final_dir);
            let scan = load_workspace_files_from_dir(&dir_path, &workspace.exclude)?;
            let final_step = manifest.steps.len().max(1) as i32;
            specs.push(WorkspaceSnapshotSpec {
                step_number: final_step,
                snapshot_type: "end".to_string(),
                files: scan.files,
                skipped_files: scan.skipped_files,
            });
        }
    }

    Ok(Some((workspace.structure_type.clone(), specs)))
}

async fn sync_workspace_snapshots(
    client: &ApiClient,
    codelab_id: &str,
    structure_type: &str,
    snapshots: &[WorkspaceSnapshotSpec],
) -> Result<WorkspaceSyncSummary> {
    if structure_type != "folder" && structure_type != "branch" {
        bail!("Unsupported workspace structure_type `{structure_type}`. Use `folder` or `branch`.");
    }

    let mut workspace_created = false;
    match client.workspace_info(codelab_id).await {
        Ok(existing) => {
            if existing.structure_type != structure_type {
                bail!(
                    "Existing workspace for `{codelab_id}` uses `{}` structure, which does not match `{structure_type}`. Delete it first with `oc workspace delete --codelab-id {codelab_id}` or match its structure_type.",
                    existing.structure_type
                );
            }
        }
        Err(_) => {
            let initial_files = if structure_type == "branch" {
                snapshots.first().map(|s| s.files.clone())
            } else {
                None
            };
            client
                .create_workspace(&CreateCodeServerRequest {
                    codelab_id: codelab_id.to_string(),
                    workspace_files: initial_files,
                    structure_type: Some(structure_type.to_string()),
                })
                .await?;
            workspace_created = true;
        }
    }

    let mut files_synced = 0usize;
    let mut skipped_files = 0usize;
    let mut snapshot_names = Vec::with_capacity(snapshots.len());

    if structure_type == "folder" {
        let mut existing_folders = client.list_workspace_folders(codelab_id).await?;
        for snapshot in snapshots {
            let name = format!("step-{}-{}", snapshot.step_number, snapshot.snapshot_type);
            files_synced += snapshot.files.len();
            skipped_files += snapshot.skipped_files;

            if existing_folders.iter().any(|item| item == &name) {
                let existing_files = client
                    .list_workspace_folder_files(codelab_id, &name)
                    .await?;
                let next_paths: std::collections::HashSet<&str> =
                    snapshot.files.iter().map(|f| f.path.as_str()).collect();
                let delete_files: Vec<String> = existing_files
                    .into_iter()
                    .filter(|path| !next_paths.contains(path.as_str()))
                    .collect();
                client
                    .update_workspace_folder_files(
                        codelab_id,
                        &name,
                        &UpdateWorkspaceFilesRequest {
                            files: snapshot.files.clone(),
                            delete_files: (!delete_files.is_empty()).then_some(delete_files),
                            commit_message: None,
                        },
                    )
                    .await?;
            } else {
                client
                    .create_workspace_folder(
                        codelab_id,
                        snapshot.step_number,
                        &snapshot.snapshot_type,
                        snapshot.files.clone(),
                    )
                    .await?;
                existing_folders.push(name.clone());
            }
            snapshot_names.push(name);
        }
    } else {
        let mut existing_branches = client.list_workspace_branches(codelab_id).await?;
        for snapshot in snapshots {
            let name = format!("step-{}-{}", snapshot.step_number, snapshot.snapshot_type);
            files_synced += snapshot.files.len();
            skipped_files += snapshot.skipped_files;

            if !existing_branches.iter().any(|item| item == &name) {
                client
                    .create_workspace_branch(
                        codelab_id,
                        snapshot.step_number,
                        &snapshot.snapshot_type,
                    )
                    .await?;
                existing_branches.push(name.clone());
            }

            let existing_files = client.list_workspace_files(codelab_id, &name).await?;
            let next_paths: std::collections::HashSet<&str> =
                snapshot.files.iter().map(|f| f.path.as_str()).collect();
            let delete_files: Vec<String> = existing_files
                .into_iter()
                .filter(|path| !next_paths.contains(path.as_str()))
                .collect();
            client
                .update_workspace_branch_files(
                    codelab_id,
                    &name,
                    &UpdateWorkspaceFilesRequest {
                        files: snapshot.files.clone(),
                        delete_files: (!delete_files.is_empty()).then_some(delete_files),
                        commit_message: Some(format!(
                            "Sync step {} {}",
                            snapshot.step_number, snapshot.snapshot_type
                        )),
                    },
                )
                .await?;
            snapshot_names.push(name);
        }
    }

    Ok(WorkspaceSyncSummary {
        status: "ok".to_string(),
        codelab_id: codelab_id.to_string(),
        structure_type: structure_type.to_string(),
        workspace_created,
        snapshots_synced: snapshots.len(),
        files_synced,
        skipped_files,
        snapshot_names,
    })
}

async fn validate_codelab_manifest_bundle(
    manifest_input: &Path,
) -> Result<ManifestValidationReport> {
    let manifest_path = resolve_manifest_path(manifest_input)?;
    let loaded = load_codelab_manifest(&manifest_path).await?;
    let mut warnings = Vec::new();

    if let Some(guide_rel) = loaded.guide_markdown.as_deref() {
        let guide_path = resolve_manifest_relative_path(&manifest_path, guide_rel);
        let guide_content = tokio::fs::read_to_string(&guide_path)
            .await
            .with_context(|| format!("Failed to read guide_markdown {}", guide_path.display()))?;
        if guide_content.trim().is_empty() {
            warnings.push(format!("Guide file `{guide_rel}` is empty."));
        }
    }

    if loaded.steps.is_empty() {
        warnings.push("Manifest defines 0 steps.".to_string());
    }
    for step in &loaded.steps {
        let step_path = resolve_manifest_relative_path(&manifest_path, &step.file);
        let step_content = tokio::fs::read_to_string(&step_path)
            .await
            .with_context(|| {
                format!(
                    "Failed to read step `{}` file {}",
                    step.title,
                    step_path.display()
                )
            })?;
        if step_content.trim().is_empty() {
            warnings.push(format!("Step file `{}` is empty.", step.file));
        }
    }

    for material in &loaded.materials {
        match material.material_type.as_str() {
            "file" => {
                let rel = material.file.as_deref().unwrap_or_default();
                let mat_path = resolve_manifest_relative_path(&manifest_path, rel);
                if !mat_path.is_file() {
                    bail!(
                        "Material `{}` references missing file {}",
                        material.title,
                        mat_path.display()
                    );
                }
            }
            "link" => {
                if let Some(url) = material.url.as_deref() {
                    if url.contains("YOUR_ORG/") {
                        warnings.push(format!(
                            "Material `{}` URL still contains placeholder `YOUR_ORG/`: {url}",
                            material.title
                        ));
                    }
                }
            }
            _ => {}
        }
    }

    let workspace_summary = match plan_manifest_workspace_snapshots(&loaded, &manifest_path)? {
        Some((structure_type, specs)) => {
            let files: usize = specs.iter().map(|s| s.files.len()).sum();
            let skipped_files: usize = specs.iter().map(|s| s.skipped_files).sum();
            if skipped_files > 0 {
                warnings.push(format!(
                    "Workspace scan skipped {skipped_files} binary, symlink, or >2MiB files."
                ));
            }
            Some(WorkspaceValidationSummary {
                structure_type,
                snapshots: specs.len(),
                files,
                skipped_files,
            })
        }
        None => None,
    };

    Ok(ManifestValidationReport {
        status: "ok".to_string(),
        manifest: manifest_path,
        title: loaded.title,
        steps: loaded.steps.len(),
        quizzes: loaded.quizzes.len(),
        materials: loaded.materials.len(),
        workspace: workspace_summary,
        warnings,
    })
}

pub(crate) async fn push_codelab_manifest(
    client: &ApiClient,
    options: &PushManifestOptions,
) -> Result<PushManifestSummary> {
    let manifest_path = resolve_manifest_path(&options.manifest)?;
    let mut loaded = load_codelab_manifest(&manifest_path).await?;

    let mut target_id = options.id.clone().or_else(|| loaded.id.clone());
    if target_id.is_none() && options.upsert_by_title {
        let existing = client.list_codelabs().await?;
        let matches: Vec<String> = existing
            .into_iter()
            .filter(|c| c.title == loaded.title)
            .map(|c| c.id)
            .collect();
        match matches.len() {
            0 => {}
            1 => {
                target_id = Some(matches[0].clone());
            }
            _ => {
                bail!(
                    "Multiple codelabs match title `{}` ({}). Pass `--id <id>` explicitly.",
                    loaded.title,
                    matches.join(", ")
                );
            }
        }
    }

    let create_payload = create_codelab_payload_from_manifest(&loaded, &manifest_path).await?;
    let steps_payload = create_steps_payload_from_manifest(&loaded, &manifest_path).await?;

    for material in &loaded.materials {
        if material.material_type == "file" {
            let rel = material
                .file
                .as_deref()
                .ok_or_else(|| anyhow!("File material `{}` is missing `file`", material.title))?;
            let source_path = resolve_manifest_relative_path(&manifest_path, rel);
            if !source_path.is_file() {
                bail!(
                    "File material `{}` references missing file {}",
                    material.title,
                    source_path.display()
                );
            }
        }
    }

    let workspace_plan = if options.skip_workspace {
        None
    } else {
        plan_manifest_workspace_snapshots(&loaded, &manifest_path)?
    };
    let workspace_snapshots = workspace_plan
        .as_ref()
        .map(|(_, specs)| specs.len())
        .unwrap_or(0);

    if options.dry_run {
        let operation = if target_id.is_some() {
            "update"
        } else {
            "create"
        };
        return Ok(PushManifestSummary {
            status: "dry_run".to_string(),
            dry_run: true,
            operation: operation.to_string(),
            codelab_id: target_id,
            manifest: manifest_path,
            steps: steps_payload.steps.len(),
            quizzes: loaded.quizzes.len(),
            materials: loaded.materials.len(),
            workspace_synced: false,
            workspace_snapshots,
            wrote_id: false,
        });
    }

    let (codelab, operation) = match target_id.as_deref() {
        Some(codelab_id) => (
            client.update_codelab(codelab_id, &create_payload).await?,
            "updated",
        ),
        None => (client.create_codelab(&create_payload).await?, "created"),
    };
    client.push_steps(&codelab.id, &steps_payload).await?;
    sync_manifest_quizzes(client, &codelab.id, &loaded.quizzes).await?;
    sync_manifest_materials(client, &codelab.id, &loaded.materials, &manifest_path).await?;

    let workspace_synced = if let Some((structure_type, specs)) = &workspace_plan {
        sync_workspace_snapshots(client, &codelab.id, structure_type, specs).await?;
        true
    } else {
        false
    };

    let mut wrote_id = false;
    if options.write_id && loaded.id.as_deref() != Some(codelab.id.as_str()) {
        loaded.id = Some(codelab.id.clone());
        write_codelab_manifest(&manifest_path, &loaded).await?;
        wrote_id = true;
    }

    Ok(PushManifestSummary {
        status: "ok".to_string(),
        dry_run: false,
        operation: operation.to_string(),
        codelab_id: Some(codelab.id),
        manifest: manifest_path,
        steps: steps_payload.steps.len(),
        quizzes: loaded.quizzes.len(),
        materials: loaded.materials.len(),
        workspace_synced,
        workspace_snapshots,
        wrote_id,
    })
}

async fn fetch_codelab_status(
    client: &ApiClient,
    codelab_id: &str,
) -> Result<CodelabStatusSummary> {
    let (codelab, steps) = client.get_codelab(codelab_id).await?;
    let attendees = client.get_attendees(codelab_id).await?;
    let help_requests = client.get_help_requests(codelab_id).await?;
    let submissions = client.get_submissions(codelab_id).await?;
    let feedback = client.get_feedback(codelab_id).await?;
    let materials = client.get_materials(codelab_id).await?;
    let quizzes = client.get_quizzes(codelab_id).await?;
    let workspace_structure = client
        .workspace_info(codelab_id)
        .await
        .ok()
        .map(|info| info.structure_type);

    let attendees_total = attendees.len();
    let attendees_completed = attendees.iter().filter(|a| a.is_completed != 0).count();
    let completion_rate_pct = if attendees_total > 0 {
        (attendees_completed as f64 / attendees_total as f64) * 100.0
    } else {
        0.0
    };
    let help_requests_open = help_requests.iter().filter(|h| h.status == "open").count();
    let help_requests_resolved = help_requests.len().saturating_sub(help_requests_open);

    let difficulty_scores: Vec<f64> = feedback
        .iter()
        .filter_map(|f| f.difficulty.trim().parse::<f64>().ok())
        .collect();
    let avg_difficulty = (!difficulty_scores.is_empty())
        .then(|| difficulty_scores.iter().sum::<f64>() / difficulty_scores.len() as f64);

    let satisfaction_scores: Vec<f64> = feedback
        .iter()
        .filter_map(|f| f.satisfaction.trim().parse::<f64>().ok())
        .collect();
    let avg_satisfaction = (!satisfaction_scores.is_empty())
        .then(|| satisfaction_scores.iter().sum::<f64>() / satisfaction_scores.len() as f64);

    Ok(CodelabStatusSummary {
        codelab_id: codelab.id,
        title: codelab.title,
        is_public: codelab.is_public != 0,
        steps_total: steps.len(),
        attendees_total,
        attendees_completed,
        completion_rate_pct,
        help_requests_open,
        help_requests_resolved,
        submissions_total: submissions.len(),
        quizzes_total: quizzes.len(),
        materials_total: materials.len(),
        feedback_total: feedback.len(),
        avg_difficulty,
        avg_satisfaction,
        workspace_structure,
    })
}

async fn run_backup_command(
    global: &GlobalOptions,
    client: &ApiClient,
    command: BackupCommand,
) -> Result<()> {
    match command {
        BackupCommand::Export { output } => {
            let archive = client.export_backup().await?;
            let output = output.unwrap_or_else(|| PathBuf::from("backup_full.zip"));
            tokio::fs::write(&output, archive)
                .await
                .with_context(|| format!("Failed to write {}", output.display()))?;

            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "output": output,
                }))?;
            } else {
                println!("Exported backup to {}", output.display());
            }
        }
        BackupCommand::Inspect { file } => {
            let summary = client.inspect_backup(&file).await?;
            if global.json {
                print_json(&summary)?;
            } else {
                print_backup_summary(&summary);
            }
        }
        BackupCommand::Restore { file } => {
            client.restore_backup(&file).await?;
            if global.json {
                print_json(&serde_json::json!({ "status": "ok" }))?;
            } else {
                println!("Restored backup from {}", file.display());
            }
        }
    }
    Ok(())
}

async fn run_audit_command(
    global: &GlobalOptions,
    client: &ApiClient,
    command: AuditCommand,
) -> Result<()> {
    match command {
        AuditCommand::Logs {
            limit,
            offset,
            action,
            codelab_id,
        } => {
            let logs = client
                .audit_logs(limit, offset, action.as_deref(), codelab_id.as_deref())
                .await?;
            if global.json {
                print_json(&logs)?;
            } else {
                print_audit_logs(&logs);
            }
        }
    }
    Ok(())
}

async fn run_workspace_command(
    global: &GlobalOptions,
    client: &ApiClient,
    command: WorkspaceCommand,
) -> Result<()> {
    match command {
        WorkspaceCommand::Create {
            codelab_id,
            structure_type,
            files_json,
            dir,
            exclude,
        } => {
            let workspace_files = match (files_json, dir) {
                (Some(path), None) => Some(load_workspace_files(&path).await?),
                (None, Some(dir_path)) => {
                    Some(load_workspace_files_from_dir(&dir_path, &exclude)?.files)
                }
                (None, None) => None,
                (Some(_), Some(_)) => bail!("Use either --files-json or --dir, not both."),
            };
            let info = client
                .create_workspace(&CreateCodeServerRequest {
                    codelab_id,
                    workspace_files,
                    structure_type,
                })
                .await?;
            if global.json {
                print_json(&info)?;
            } else {
                print_workspace_info(&info);
            }
        }
        WorkspaceCommand::Info { codelab_id } => {
            let info = client.workspace_info(&codelab_id).await?;
            if global.json {
                print_json(&info)?;
            } else {
                print_workspace_info(&info);
            }
        }
        WorkspaceCommand::Download { codelab_id, output } => {
            let archive = client.download_workspace(&codelab_id).await?;
            let output =
                output.unwrap_or_else(|| PathBuf::from(format!("workspace_{codelab_id}.tar.gz")));
            tokio::fs::write(&output, archive)
                .await
                .with_context(|| format!("Failed to write {}", output.display()))?;
            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "output": output,
                }))?;
            } else {
                println!(
                    "Downloaded workspace for {codelab_id} to {}",
                    output.display()
                );
            }
        }
        WorkspaceCommand::Delete { codelab_id } => {
            client.delete_workspace(&codelab_id).await?;
            if global.json {
                print_json(&serde_json::json!({ "status": "ok" }))?;
            } else {
                println!("Deleted workspace for {codelab_id}");
            }
        }
        WorkspaceCommand::Branches { codelab_id } => {
            let branches = client.list_workspace_branches(&codelab_id).await?;
            if global.json {
                print_json(&branches)?;
            } else {
                println!("Branches for {codelab_id}:");
                for branch in branches {
                    println!("- {branch}");
                }
            }
        }
        WorkspaceCommand::BranchCreate {
            codelab_id,
            step_number,
            branch_type,
        } => {
            client
                .create_workspace_branch(&codelab_id, step_number, &branch_type)
                .await?;
            if global.json {
                print_json(&serde_json::json!({ "status": "ok" }))?;
            } else {
                println!(
                    "Created branch snapshot for codelab {} step {} ({})",
                    codelab_id, step_number, branch_type
                );
            }
        }
        WorkspaceCommand::BranchFiles { codelab_id, branch } => {
            let files = client.list_workspace_files(&codelab_id, &branch).await?;
            if global.json {
                print_json(&files)?;
            } else {
                println!("Branch files for {codelab_id} ({branch}):");
                for file in files {
                    println!("- {file}");
                }
            }
        }
        WorkspaceCommand::BranchRead {
            codelab_id,
            branch,
            file,
        } => {
            let content = client
                .read_workspace_file(&codelab_id, &branch, &file)
                .await?;
            if global.json {
                print_json(&serde_json::json!({
                    "codelab_id": codelab_id,
                    "branch": branch,
                    "file": file,
                    "content": content,
                }))?;
            } else {
                println!("{content}");
            }
        }
        WorkspaceCommand::BranchUpdate {
            codelab_id,
            branch,
            files_json,
            dir,
            exclude,
            delete_json,
            commit_message,
        } => {
            let payload = match (files_json, dir) {
                (Some(path), None) => {
                    load_workspace_update_request(&path, delete_json.as_deref(), commit_message)
                        .await?
                }
                (None, Some(dir_path)) => {
                    load_workspace_update_from_dir(
                        &dir_path,
                        &exclude,
                        delete_json.as_deref(),
                        commit_message,
                    )
                    .await?
                }
                _ => bail!("Specify exactly one of --files-json or --dir."),
            };
            client
                .update_workspace_branch_files(&codelab_id, &branch, &payload)
                .await?;
            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "codelab_id": codelab_id,
                    "branch": branch,
                    "files_updated": payload.files.len(),
                    "files_deleted": payload.delete_files.as_ref().map(|items| items.len()).unwrap_or(0),
                }))?;
            } else {
                println!(
                    "Updated branch {} for {} ({} writes, {} deletes)",
                    branch,
                    codelab_id,
                    payload.files.len(),
                    payload
                        .delete_files
                        .as_ref()
                        .map(|items| items.len())
                        .unwrap_or(0)
                );
            }
        }
        WorkspaceCommand::Folders { codelab_id } => {
            let folders = client.list_workspace_folders(&codelab_id).await?;
            if global.json {
                print_json(&folders)?;
            } else {
                println!("Folders for {codelab_id}:");
                for folder in folders {
                    println!("- {folder}");
                }
            }
        }
        WorkspaceCommand::FolderCreate {
            codelab_id,
            step_number,
            folder_type,
            files_json,
            dir,
            exclude,
        } => {
            let files = match (files_json, dir) {
                (Some(path), None) => load_workspace_files(&path).await?,
                (None, Some(dir_path)) => load_workspace_files_from_dir(&dir_path, &exclude)?.files,
                _ => bail!("Specify exactly one of --files-json or --dir."),
            };
            client
                .create_workspace_folder(&codelab_id, step_number, &folder_type, files)
                .await?;
            if global.json {
                print_json(&serde_json::json!({ "status": "ok" }))?;
            } else {
                println!(
                    "Created folder snapshot for codelab {} step {} ({})",
                    codelab_id, step_number, folder_type
                );
            }
        }
        WorkspaceCommand::FolderFiles { codelab_id, folder } => {
            let files = client
                .list_workspace_folder_files(&codelab_id, &folder)
                .await?;
            if global.json {
                print_json(&files)?;
            } else {
                println!("Folder files for {codelab_id} ({folder}):");
                for file in files {
                    println!("- {file}");
                }
            }
        }
        WorkspaceCommand::FolderRead {
            codelab_id,
            folder,
            file,
        } => {
            let content = client
                .read_workspace_folder_file(&codelab_id, &folder, &file)
                .await?;
            if global.json {
                print_json(&serde_json::json!({
                    "codelab_id": codelab_id,
                    "folder": folder,
                    "file": file,
                    "content": content,
                }))?;
            } else {
                println!("{content}");
            }
        }
        WorkspaceCommand::FolderUpdate {
            codelab_id,
            folder,
            files_json,
            dir,
            exclude,
            delete_json,
        } => {
            let payload = match (files_json, dir) {
                (Some(path), None) => {
                    load_workspace_update_request(&path, delete_json.as_deref(), None).await?
                }
                (None, Some(dir_path)) => {
                    load_workspace_update_from_dir(
                        &dir_path,
                        &exclude,
                        delete_json.as_deref(),
                        None,
                    )
                    .await?
                }
                _ => bail!("Specify exactly one of --files-json or --dir."),
            };
            client
                .update_workspace_folder_files(&codelab_id, &folder, &payload)
                .await?;
            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "codelab_id": codelab_id,
                    "folder": folder,
                    "files_updated": payload.files.len(),
                    "files_deleted": payload.delete_files.as_ref().map(|items| items.len()).unwrap_or(0),
                }))?;
            } else {
                println!(
                    "Updated folder {} for {} ({} writes, {} deletes)",
                    folder,
                    codelab_id,
                    payload.files.len(),
                    payload
                        .delete_files
                        .as_ref()
                        .map(|items| items.len())
                        .unwrap_or(0)
                );
            }
        }
        WorkspaceCommand::SyncDir {
            codelab_id,
            structure_type,
            starter_dir,
            final_dir,
            step_number,
            final_step_number,
            exclude,
        } => {
            let mut snapshots = Vec::new();
            if let Some(starter) = starter_dir {
                let scan = load_workspace_files_from_dir(&starter, &exclude)?;
                snapshots.push(WorkspaceSnapshotSpec {
                    step_number,
                    snapshot_type: "start".to_string(),
                    files: scan.files,
                    skipped_files: scan.skipped_files,
                });
            }
            if let Some(final_path) = final_dir {
                let scan = load_workspace_files_from_dir(&final_path, &exclude)?;
                snapshots.push(WorkspaceSnapshotSpec {
                    step_number: final_step_number.unwrap_or(step_number),
                    snapshot_type: "end".to_string(),
                    files: scan.files,
                    skipped_files: scan.skipped_files,
                });
            }
            let summary =
                sync_workspace_snapshots(client, &codelab_id, &structure_type, &snapshots).await?;
            if global.json {
                print_json(&summary)?;
            } else {
                println!(
                    "Synced workspace for {} ({}, {} snapshots, {} files, {} skipped)",
                    codelab_id,
                    summary.structure_type,
                    summary.snapshots_synced,
                    summary.files_synced,
                    summary.skipped_files
                );
                for snap in &summary.snapshot_names {
                    println!("- {snap}");
                }
            }
        }
    }
    Ok(())
}

async fn run_attendee_command(
    global: &GlobalOptions,
    client: &ApiClient,
    session_file: &Path,
    session: Option<&StoredSession>,
    command: AttendeeCommand,
) -> Result<()> {
    match command {
        AttendeeCommand::Join {
            codelab_id,
            name,
            code,
            email,
        } => {
            let (stored_session, attendee) = client
                .register_attendee(&codelab_id, &name, &code, email.as_deref())
                .await?;
            save_session(session_file, &stored_session)?;
            if global.json {
                print_json(&serde_json::json!({
                    "session_file": session_file,
                    "attendee": attendee,
                }))?;
            } else {
                println!("Joined codelab {}", attendee.codelab_id);
                println!("attendee_id: {}", attendee.id);
                println!("name: {}", attendee.name);
                println!("session_file: {}", session_file.display());
            }
        }
        AttendeeCommand::List { codelab_id } => {
            let attendees = client.get_attendees(&codelab_id).await?;
            if global.json {
                print_json(&attendees)?;
            } else {
                print_json(&attendees)?;
            }
        }
        AttendeeCommand::Complete { codelab_id } => {
            client.complete_codelab(&codelab_id).await?;
            if global.json {
                print_json(&serde_json::json!({ "status": "ok", "codelab_id": codelab_id }))?;
            } else {
                println!("Completed codelab {codelab_id}");
            }
        }
        AttendeeCommand::Certificate { attendee_id } => {
            let attendee_id = resolve_attendee_id(attendee_id, session, "attendee certificate")?;
            let certificate = client.get_certificate(&attendee_id).await?;
            if global.json {
                print_json(&certificate)?;
            } else {
                print_json(&certificate)?;
            }
        }
    }

    Ok(())
}

async fn run_helpdesk_command(
    global: &GlobalOptions,
    client: &ApiClient,
    command: HelpDeskCommand,
) -> Result<()> {
    match command {
        HelpDeskCommand::Request {
            codelab_id,
            step_number,
        } => {
            client.request_help(&codelab_id, step_number).await?;
            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "codelab_id": codelab_id,
                    "step_number": step_number,
                }))?;
            } else {
                println!("Requested help for {codelab_id} step {step_number}");
            }
        }
        HelpDeskCommand::List { codelab_id } => {
            let requests = client.get_help_requests(&codelab_id).await?;
            if global.json {
                print_json(&requests)?;
            } else {
                print_json(&requests)?;
            }
        }
        HelpDeskCommand::Resolve {
            codelab_id,
            help_id,
        } => {
            client.resolve_help_request(&codelab_id, &help_id).await?;
            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "codelab_id": codelab_id,
                    "help_id": help_id,
                }))?;
            } else {
                println!("Resolved help request {help_id}");
            }
        }
    }

    Ok(())
}

async fn run_feedback_command(
    global: &GlobalOptions,
    client: &ApiClient,
    command: FeedbackCommand,
) -> Result<()> {
    match command {
        FeedbackCommand::Submit {
            codelab_id,
            difficulty,
            satisfaction,
            comment,
        } => {
            client
                .submit_feedback(&codelab_id, &difficulty, &satisfaction, comment.as_deref())
                .await?;
            if global.json {
                print_json(&serde_json::json!({ "status": "ok", "codelab_id": codelab_id }))?;
            } else {
                println!("Submitted feedback for {codelab_id}");
            }
        }
        FeedbackCommand::List { codelab_id } => {
            let feedback = client.get_feedback(&codelab_id).await?;
            if global.json {
                print_json(&feedback)?;
            } else {
                print_json(&feedback)?;
            }
        }
    }

    Ok(())
}

async fn run_material_command(
    global: &GlobalOptions,
    client: &ApiClient,
    command: MaterialCommand,
) -> Result<()> {
    match command {
        MaterialCommand::List { codelab_id } => {
            let materials = client.get_materials(&codelab_id).await?;
            if global.json {
                print_json(&materials)?;
            } else {
                print_json(&materials)?;
            }
        }
        MaterialCommand::Upload { file } => {
            let uploaded = client.upload_material(&file).await?;
            print_uploaded_material(global, &uploaded)?;
        }
        MaterialCommand::Add {
            codelab_id,
            title,
            material_type,
            link_url,
            file_path,
        } => {
            let material = client
                .add_material(
                    &codelab_id,
                    &CreateMaterial {
                        title,
                        material_type,
                        link_url,
                        file_path,
                    },
                )
                .await?;
            if global.json {
                print_json(&material)?;
            } else {
                println!("Added material {}", material.id);
                println!("title: {}", material.title);
            }
        }
        MaterialCommand::Delete {
            codelab_id,
            material_id,
        } => {
            client.delete_material(&codelab_id, &material_id).await?;
            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "material_id": material_id,
                }))?;
            } else {
                println!("Deleted material {material_id}");
            }
        }
    }

    Ok(())
}

async fn run_quiz_command(
    global: &GlobalOptions,
    client: &ApiClient,
    command: QuizCommand,
) -> Result<()> {
    match command {
        QuizCommand::List { codelab_id } => {
            let quizzes = client.get_quizzes(&codelab_id).await?;
            if global.json {
                print_json(&quizzes)?;
            } else {
                print_json(&quizzes)?;
            }
        }
        QuizCommand::Update { codelab_id, file } => {
            let quizzes = load_json_file::<Vec<CreateQuiz>>(&file).await?;
            client.update_quizzes(&codelab_id, &quizzes).await?;
            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "codelab_id": codelab_id,
                    "quizzes": quizzes.len(),
                }))?;
            } else {
                println!("Updated {} quizzes for {}", quizzes.len(), codelab_id);
            }
        }
        QuizCommand::Submit { codelab_id, file } => {
            let payload = load_quiz_submission_payload(&file).await?;
            client.submit_quiz(&codelab_id, &payload).await?;
            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "codelab_id": codelab_id,
                    "submissions": payload.submissions.len(),
                }))?;
            } else {
                println!(
                    "Submitted {} quiz answers for {}",
                    payload.submissions.len(),
                    codelab_id
                );
            }
        }
        QuizCommand::Submissions { codelab_id } => {
            let submissions = client.get_quiz_submissions(&codelab_id).await?;
            if global.json {
                print_json(&submissions)?;
            } else {
                print_json(&submissions)?;
            }
        }
    }

    Ok(())
}

async fn run_submission_command(
    global: &GlobalOptions,
    client: &ApiClient,
    session: Option<&StoredSession>,
    command: SubmissionCommand,
) -> Result<()> {
    match command {
        SubmissionCommand::List { codelab_id } => {
            let submissions = client.get_submissions(&codelab_id).await?;
            if global.json {
                print_json(&submissions)?;
            } else {
                print_json(&submissions)?;
            }
        }
        SubmissionCommand::File {
            codelab_id,
            attendee_id,
            file,
        } => {
            let attendee_id = resolve_attendee_id(attendee_id, session, "submission file")?;
            let submission = client
                .submit_submission_file(&codelab_id, &attendee_id, &file)
                .await?;
            if global.json {
                print_json(&submission)?;
            } else {
                println!("Uploaded submission {}", submission.id);
                println!("file_name: {}", submission.file_name);
            }
        }
        SubmissionCommand::Link {
            codelab_id,
            attendee_id,
            url,
            title,
        } => {
            let attendee_id = resolve_attendee_id(attendee_id, session, "submission link")?;
            let submission = client
                .submit_submission_link(&codelab_id, &attendee_id, &url, title.as_deref())
                .await?;
            if global.json {
                print_json(&submission)?;
            } else {
                println!("Created link submission {}", submission.id);
                println!(
                    "url: {}",
                    submission
                        .link_url
                        .as_deref()
                        .unwrap_or(&submission.file_path)
                );
            }
        }
        SubmissionCommand::Delete {
            codelab_id,
            attendee_id,
            submission_id,
        } => {
            let attendee_id = resolve_attendee_id(attendee_id, session, "submission delete")?;
            client
                .delete_submission(&codelab_id, &attendee_id, &submission_id)
                .await?;
            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "submission_id": submission_id,
                }))?;
            } else {
                println!("Deleted submission {submission_id}");
            }
        }
    }

    Ok(())
}

async fn run_chat_command(
    global: &GlobalOptions,
    client: &ApiClient,
    command: ChatCommand,
) -> Result<()> {
    match command {
        ChatCommand::History { codelab_id } => {
            let history = client.get_chat_history(&codelab_id).await?;
            if global.json {
                print_json(&history)?;
            } else {
                print_json(&history)?;
            }
        }
    }

    Ok(())
}

async fn run_upload_command(
    global: &GlobalOptions,
    client: &ApiClient,
    command: UploadCommand,
) -> Result<()> {
    match command {
        UploadCommand::Image { file } => {
            let uploaded = client.upload_image(&file).await?;
            if global.json {
                print_json(&uploaded)?;
            } else {
                println!("Uploaded image {}", uploaded.url);
            }
        }
    }

    Ok(())
}

async fn run_inline_command(
    global: &GlobalOptions,
    client: &ApiClient,
    command: InlineCommand,
) -> Result<()> {
    match command {
        InlineCommand::List {
            codelab_id,
            target_type,
            target_step_id,
        } => {
            let threads = client
                .get_inline_comments(
                    &codelab_id,
                    target_type.as_deref(),
                    target_step_id.as_deref(),
                )
                .await?;
            if global.json {
                print_json(&threads)?;
            } else {
                print_json(&threads)?;
            }
        }
        InlineCommand::Create { codelab_id, file } => {
            let payload = load_json_file::<CreateInlineCommentPayload>(&file).await?;
            let thread = client.create_inline_comment(&codelab_id, &payload).await?;
            if global.json {
                print_json(&thread)?;
            } else {
                print_json(&thread)?;
            }
        }
        InlineCommand::Reply {
            codelab_id,
            thread_id,
            file,
        } => {
            let payload = load_json_file::<ReplyInlineCommentPayload>(&file).await?;
            let thread = client
                .reply_inline_comment(&codelab_id, &thread_id, &payload)
                .await?;
            if global.json {
                print_json(&thread)?;
            } else {
                print_json(&thread)?;
            }
        }
        InlineCommand::Delete {
            codelab_id,
            thread_id,
            comment_id,
        } => {
            let result = client
                .delete_inline_comment(&codelab_id, &thread_id, &comment_id)
                .await?;
            if global.json {
                print_json(&result)?;
            } else {
                print_json(&result)?;
            }
        }
    }

    Ok(())
}

async fn run_ai_command(
    global: &GlobalOptions,
    client: &ApiClient,
    command: AiCommand,
) -> Result<()> {
    match command {
        AiCommand::Conversations { codelab_id } => {
            let conversations = client.get_ai_conversations(&codelab_id).await?;
            if global.json {
                print_json(&conversations)?;
            } else {
                print_json(&conversations)?;
            }
        }
        AiCommand::Stream { file } => {
            let payload = load_json_file::<AiRequest>(&file).await?;
            let stream = client.stream_ai(&payload).await?;
            if global.json {
                print_json(&serde_json::json!({ "stream": stream }))?;
            } else {
                println!("{stream}");
            }
        }
        AiCommand::Save { file } => {
            let payload = load_json_file::<SaveAiConversationPayload>(&file).await?;
            let result = client.save_ai_conversation(&payload).await?;
            if global.json {
                print_json(&result)?;
            } else {
                print_json(&result)?;
            }
        }
        AiCommand::Threads => {
            let threads = client.get_ai_threads().await?;
            if global.json {
                print_json(&threads)?;
            } else {
                print_json(&threads)?;
            }
        }
        AiCommand::ThreadCreate { title, codelab_id } => {
            let thread = client
                .create_ai_thread(&title, codelab_id.as_deref())
                .await?;
            if global.json {
                print_json(&thread)?;
            } else {
                println!("Created AI thread {}", thread.id);
                println!("title: {}", thread.title);
            }
        }
        AiCommand::ThreadDelete { thread_id } => {
            client.delete_ai_thread(&thread_id).await?;
            if global.json {
                print_json(&serde_json::json!({ "status": "ok", "thread_id": thread_id }))?;
            } else {
                println!("Deleted AI thread {thread_id}");
            }
        }
        AiCommand::Messages { thread_id } => {
            let messages = client.get_ai_messages(&thread_id).await?;
            if global.json {
                print_json(&messages)?;
            } else {
                print_json(&messages)?;
            }
        }
        AiCommand::MessageAdd { thread_id, file } => {
            let payload = load_json_file::<AddAiMessagePayload>(&file).await?;
            let message = client.add_ai_message(&thread_id, &payload).await?;
            if global.json {
                print_json(&message)?;
            } else {
                println!("Added AI message {}", message.id);
                println!("role: {}", message.role);
            }
        }
    }

    Ok(())
}

fn print_uploaded_material(global: &GlobalOptions, uploaded: &UploadedMaterial) -> Result<()> {
    if global.json {
        print_json(uploaded)
    } else {
        println!("url: {}", uploaded.url);
        println!("original_name: {}", uploaded.original_name);
        Ok(())
    }
}

async fn run_connect_command(global: &GlobalOptions, command: ConnectCommand) -> Result<()> {
    match command {
        ConnectCommand::Add {
            name,
            url,
            runtime,
            activate,
        } => {
            let (config, became_current) =
                save_connection_profile(&global.config_file, &name, &url, runtime, activate)?;

            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "profile": name,
                    "current": config.current_profile,
                    "config_file": global.config_file,
                }))?;
            } else {
                println!("Saved profile `{name}` to {}", global.config_file.display());
                if became_current {
                    println!("current_profile: {name}");
                }
            }
        }
        ConnectCommand::Use { name } => {
            let mut config = load_config(&global.config_file)?;
            let name = match name {
                Some(name) => name,
                None if interactive_terminal_available() => prompt_connect_use_name(&config)?,
                None => bail!("Missing --name"),
            };
            if !config.profiles.contains_key(&name) {
                bail!("Unknown profile: {name}");
            }
            config.current_profile = Some(name.clone());
            save_config(&global.config_file, &config)?;

            if global.json {
                print_json(&serde_json::json!({
                    "status": "ok",
                    "profile": name,
                    "config_file": global.config_file,
                }))?;
            } else {
                println!("Current profile: {name}");
            }
        }
        ConnectCommand::List => {
            let config = load_config(&global.config_file)?;
            if global.json {
                let profiles = config
                    .profiles
                    .iter()
                    .map(|(name, profile)| {
                        serde_json::json!({
                            "name": name,
                            "base_url": profile.base_url,
                            "runtime": profile.runtime.as_str(),
                            "current": config.current_profile.as_deref() == Some(name.as_str()),
                        })
                    })
                    .collect::<Vec<_>>();
                print_json(&profiles)?;
            } else {
                print_connect_profiles(&config);
            }
        }
        ConnectCommand::Status => {
            let status = build_connect_status(global).await?;
            if global.json {
                print_json(&status)?;
            } else {
                print_connect_status(&status);
            }
        }
    }

    Ok(())
}

async fn run_public_command(global: &GlobalOptions, command: PublicCommand) -> Result<()> {
    match command {
        PublicCommand::Up(command) => {
            let runtime_dir = public_runtime_dir(&global.config_file);
            fs::create_dir_all(&runtime_dir)
                .with_context(|| format!("Failed to create {}", runtime_dir.display()))?;
            secure_runtime_directory(&runtime_dir)?;

            if let Ok(existing) = load_public_tunnel_state(&global.config_file) {
                if process_is_running(existing.pid) {
                    bail!(
                        "A public tunnel is already running via {} (pid {}). Run `{} public down` first.",
                        existing.tunnel.as_str(),
                        existing.pid,
                        program_name()
                    );
                }
                clear_public_tunnel_state(&global.config_file)?;
            }

            ensure_public_tunnel_available(command.tunnel)?;
            let port = resolve_public_port(&global.config_file, command.port)?;
            let log_file = command
                .log_file
                .as_deref()
                .map(normalize_user_path)
                .transpose()?
                .unwrap_or_else(|| default_public_log_file(&runtime_dir, command.tunnel));

            if let Some(parent) = log_file
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                fs::create_dir_all(parent)
                    .with_context(|| format!("Failed to create {}", parent.display()))?;
            }

            let log_handle = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&log_file)
                .with_context(|| format!("Failed to create {}", log_file.display()))?;
            let stderr_handle = log_handle
                .try_clone()
                .with_context(|| format!("Failed to clone {}", log_file.display()))?;

            let mut tunnel_command = build_public_tunnel_command(command.tunnel, port);
            let command_text = format_process_command(&tunnel_command);
            let child = tunnel_command
                .stdout(Stdio::from(log_handle))
                .stderr(Stdio::from(stderr_handle))
                .spawn()
                .with_context(|| {
                    format!(
                        "Failed to start {} tunnel on port {}",
                        command.tunnel.as_str(),
                        port
                    )
                })?;
            let pid = child.id();
            drop(child);

            let public_url = resolve_public_url(command.tunnel, port, &log_file).await;
            let attendee_url = public_url.clone();
            let admin_url = public_url.as_ref().map(|url| format!("{url}/login"));
            let api_url = public_url.as_ref().map(|url| format!("{url}/api"));

            let state = PublicTunnelState {
                tunnel: command.tunnel,
                port,
                pid,
                public_url: public_url.clone(),
                admin_url: admin_url.clone(),
                attendee_url: attendee_url.clone(),
                api_url: api_url.clone(),
                log_file: log_file.clone(),
                command: command_text.clone(),
                started_at: now_epoch_seconds() as u64,
            };
            save_public_tunnel_state(&runtime_dir, &state)?;

            if !command.no_open {
                if let Some(url) = attendee_url.as_deref() {
                    if let Err(error) = open_browser(url) {
                        eprintln!("Failed to open browser automatically: {error}");
                        eprintln!("Open this URL manually: {url}");
                    }
                }
            }

            let output = PublicTunnelOutput {
                tunnel: command.tunnel.as_str().to_string(),
                port,
                pid,
                public_url,
                admin_url,
                attendee_url,
                api_url,
                log_file,
                command: command_text,
            };

            if global.json {
                print_json(&output)?;
            } else {
                print_public_tunnel_output(&output);
            }
        }
        PublicCommand::Status => {
            let status = match load_public_tunnel_state(&global.config_file) {
                Ok(mut state) => {
                    let running = process_is_running(state.pid);
                    if running {
                        if let Some(url) =
                            resolve_public_url(state.tunnel, state.port, &state.log_file).await
                        {
                            state.public_url = Some(url.clone());
                            state.attendee_url = Some(url.clone());
                            state.admin_url = Some(format!("{url}/login"));
                            state.api_url = Some(format!("{url}/api"));
                            save_public_tunnel_state(
                                &public_runtime_dir(&global.config_file),
                                &state,
                            )?;
                        }
                    }

                    PublicTunnelStatusOutput {
                        active: running,
                        tunnel: Some(state.tunnel.as_str().to_string()),
                        port: Some(state.port),
                        pid: Some(state.pid),
                        process_running: running,
                        public_url: state.public_url,
                        admin_url: state.admin_url,
                        attendee_url: state.attendee_url,
                        api_url: state.api_url,
                        log_file: Some(state.log_file),
                        command: Some(state.command),
                        note: if running {
                            None
                        } else {
                            Some(
                                "Saved public tunnel state exists, but the process is no longer running."
                                    .to_string(),
                            )
                        },
                    }
                }
                Err(_) => PublicTunnelStatusOutput {
                    active: false,
                    tunnel: None,
                    port: None,
                    pid: None,
                    process_running: false,
                    public_url: None,
                    admin_url: None,
                    attendee_url: None,
                    api_url: None,
                    log_file: None,
                    command: None,
                    note: Some(format!(
                        "No public tunnel state found. Run `{} public up` first.",
                        program_name()
                    )),
                },
            };

            if global.json {
                print_json(&status)?;
            } else {
                print_public_tunnel_status(&status);
            }
        }
        PublicCommand::Down => match load_public_tunnel_state(&global.config_file) {
            Ok(state) => {
                let running = process_is_running(state.pid);
                if running {
                    stop_process(state.pid)?;
                }
                clear_public_tunnel_state(&global.config_file)?;

                if global.json {
                    print_json(&serde_json::json!({
                        "status": "ok",
                        "stopped": running,
                        "tunnel": state.tunnel.as_str(),
                        "pid": state.pid,
                        "log_file": state.log_file,
                    }))?;
                } else if running {
                    println!(
                        "Stopped {} public tunnel (pid {}). Logs kept at {}",
                        state.tunnel.as_str(),
                        state.pid,
                        state.log_file.display()
                    );
                } else {
                    println!(
                        "Removed stale public tunnel state for {}. Logs kept at {}",
                        state.tunnel.as_str(),
                        state.log_file.display()
                    );
                }
            }
            Err(_) => {
                if global.json {
                    print_json(&serde_json::json!({
                        "status": "ok",
                        "stopped": false,
                    }))?;
                } else {
                    println!("No saved public tunnel state. Nothing to stop.");
                }
            }
        },
    }

    Ok(())
}

async fn run_mcp_command(global: &GlobalOptions, command: McpCommand) -> Result<()> {
    match command {
        McpCommand::Serve => {
            let config = load_config(&global.config_file)?;
            let active_profile = resolve_active_profile(global, &config)?;
            let session_file = resolve_session_file(global, active_profile.as_ref());
            let session = if session_file.exists() {
                Some(load_session(&session_file).with_context(|| {
                    format!("Failed to load saved session {}", session_file.display())
                })?)
            } else {
                None
            };
            let base_url = resolve_base_url(
                global.base_url.as_deref(),
                active_profile.as_ref().map(|(_, profile)| profile),
                session.as_ref(),
            );
            let client = ApiClient::new(base_url.clone(), session.clone())?;
            let profile_name = active_profile.as_ref().map(|(name, _)| name.clone());
            let runtime_preference = active_profile
                .as_ref()
                .map(|(_, profile)| profile.runtime.as_str().to_string())
                .unwrap_or_else(|| RuntimePreference::Auto.as_str().to_string());

            let state = McpServerState {
                client,
                profile_name,
                base_url,
                session_file,
                session_role: session.as_ref().and_then(|stored| stored.role.clone()),
                session_subject: session.as_ref().and_then(|stored| stored.sub.clone()),
                runtime_preference,
            };

            serve_stdio(state).await?;
        }
    }
    Ok(())
}

fn run_bench_command(command: BenchCommand) -> Result<()> {
    let bench_args = strip_bench_arg_separator(&command.args);

    if let Some(binary_path) = find_sibling_bench_binary(command.target) {
        let status = ProcessCommand::new(&binary_path)
            .args(bench_args)
            .status()
            .with_context(|| {
                format!(
                    "Failed to launch {} benchmark runner at {}",
                    command.target.as_str(),
                    binary_path.display()
                )
            })?;
        if !status.success() {
            bail!(
                "`{} bench {}` failed with exit status {}",
                program_name(),
                command.target.as_str(),
                status
            );
        }
        return Ok(());
    }

    if let Some(backend_dir) = find_backend_dir_from_cwd() {
        let status = ProcessCommand::new("cargo")
            .arg("run")
            .arg("--release")
            .arg("--bin")
            .arg(command.target.binary_name())
            .arg("--")
            .args(bench_args)
            .current_dir(&backend_dir)
            .status()
            .with_context(|| {
                format!(
                    "Failed to launch {} benchmark runner from {}",
                    command.target.as_str(),
                    backend_dir.display()
                )
            })?;
        if !status.success() {
            bail!(
                "`{} bench {}` failed with exit status {}",
                program_name(),
                command.target.as_str(),
                status
            );
        }
        return Ok(());
    }

    bail!(
        "Could not find the `{}` benchmark runner.\n- Install the companion benchmark binaries next to `{}`.\n- Or run this command from an Open Codelabs source checkout so `cargo run --release --bin {}` can be used as a fallback.",
        command.target.binary_name(),
        program_name(),
        command.target.binary_name()
    );
}

fn save_connection_profile(
    config_file: &Path,
    name: &str,
    url: &str,
    runtime: RuntimePreference,
    activate: bool,
) -> Result<(CliConfig, bool)> {
    let mut config = load_config(config_file)?;
    config.profiles.insert(
        name.to_string(),
        ConnectionProfile {
            base_url: url.trim_end_matches('/').to_string(),
            runtime,
        },
    );
    let became_current = activate || config.current_profile.is_none();
    if became_current {
        config.current_profile = Some(name.to_string());
    }
    save_config(config_file, &config)?;
    Ok((config, became_current))
}

fn strip_bench_arg_separator(args: &[String]) -> &[String] {
    if matches!(args.first().map(String::as_str), Some("--")) {
        &args[1..]
    } else {
        args
    }
}

fn find_sibling_bench_binary(target: BenchTarget) -> Option<PathBuf> {
    let executable = env::current_exe().ok()?;
    let file_name = if cfg!(windows) {
        format!("{}.exe", target.binary_name())
    } else {
        target.binary_name().to_string()
    };
    let path = executable.parent()?.join(file_name);
    path.exists().then_some(path)
}

fn find_backend_dir_from_cwd() -> Option<PathBuf> {
    let cwd = env::current_dir().ok()?;
    for candidate in cwd.ancestors() {
        let nested_backend = candidate.join("backend").join("Cargo.toml");
        if nested_backend.exists() {
            return Some(candidate.join("backend"));
        }

        if candidate.file_name().and_then(|name| name.to_str()) == Some("backend")
            && candidate.join("Cargo.toml").exists()
        {
            return Some(candidate.to_path_buf());
        }
    }
    None
}

fn run_run_command(global: &GlobalOptions, command: RunCommand) -> Result<()> {
    let engine = resolve_container_engine(command.engine)?;
    let runtime_dir = local_stack_runtime_dir(&global.config_file);
    fs::create_dir_all(&runtime_dir)
        .with_context(|| format!("Failed to create {}", runtime_dir.display()))?;
    secure_runtime_directory(&runtime_dir)?;

    let data_dir = command
        .data_dir
        .as_deref()
        .map(normalize_user_path)
        .transpose()?
        .unwrap_or_else(default_local_stack_data_dir);
    ensure_local_stack_directories(&data_dir, command.postgres)?;
    let postgres_data_dir = data_dir.join("postgres");

    let compose_path = runtime_dir.join("compose.yml");
    let compose_text = render_local_stack_compose(&command, &data_dir, &postgres_data_dir);
    fs::write(&compose_path, compose_text)
        .with_context(|| format!("Failed to write {}", compose_path.display()))?;
    secure_runtime_file(&compose_path)?;

    let compose_base_args = compose_base_args(&compose_path);
    if command.pull {
        run_compose_command(
            &engine,
            &compose_base_args,
            &["pull".to_string()],
            "pull images for the local stack",
        )?;
    }
    run_compose_command(
        &engine,
        &compose_base_args,
        &["up".to_string(), "-d".to_string()],
        "start the local stack",
    )?;

    let frontend_url = format!("http://localhost:{}", command.frontend_port);
    let backend_url = format!("http://localhost:{}", command.backend_port);
    let admin_url = format!("{frontend_url}/login");
    let state = LocalStackState {
        engine: match engine.compose {
            ComposeCommandKind::DockerPlugin | ComposeCommandKind::DockerStandalone => {
                RunEnginePreference::Docker
            }
            ComposeCommandKind::PodmanPlugin | ComposeCommandKind::PodmanStandalone => {
                RunEnginePreference::Podman
            }
        },
        compose_file: compose_path.clone(),
        runtime_dir: runtime_dir.clone(),
        data_dir: data_dir.clone(),
        frontend_url: frontend_url.clone(),
        backend_url: backend_url.clone(),
        admin_url: admin_url.clone(),
        admin_id: command.admin_id.clone(),
        postgres: command.postgres,
    };
    save_local_stack_state(&runtime_dir, &state)?;
    let output = RunOutput {
        engine: engine.label().to_string(),
        runtime_dir,
        compose_file: compose_path.clone(),
        frontend_url: frontend_url.clone(),
        backend_url: backend_url.clone(),
        admin_url: admin_url.clone(),
        attendee_url: frontend_url.clone(),
        admin_id: command.admin_id.clone(),
        admin_password_hint: if command.admin_pw == "admin" {
            "admin (default)".to_string()
        } else {
            "custom value you supplied".to_string()
        },
        postgres: command.postgres,
        compose_command: format_compose_command(
            &engine,
            &compose_base_args,
            &["up".to_string(), "-d".to_string()],
        ),
        logs_command: format_compose_command(
            &engine,
            &compose_base_args,
            &["logs".to_string(), "-f".to_string()],
        ),
        stop_command: format_compose_command(&engine, &compose_base_args, &["down".to_string()]),
    };

    if command.open {
        if let Err(error) = open_browser(&admin_url) {
            eprintln!("Failed to open browser automatically: {error}");
            eprintln!("Open this URL manually: {admin_url}");
        }
    }

    if global.json {
        print_json(&output)?;
    } else {
        print_run_output(&output);
    }

    Ok(())
}

fn run_ps_command(global: &GlobalOptions, command: PsCommand) -> Result<()> {
    let (engine, state) = load_local_stack_engine(&global.config_file)?;
    let mut args = compose_base_args(&state.compose_file);
    args.push("ps".to_string());
    if let Some(service) = command.service {
        args.push(service);
    }
    let output = run_compose_capture_output(&engine, &args, "list local stack containers")?;
    if global.json {
        print_json(&serde_json::json!({
            "engine": engine.label(),
            "compose_file": state.compose_file,
            "stdout": output,
        }))?;
    } else {
        print!("{output}");
    }
    Ok(())
}

fn run_logs_command(global: &GlobalOptions, command: LogsCommand) -> Result<()> {
    let (engine, state) = load_local_stack_engine(&global.config_file)?;
    let mut args = compose_base_args(&state.compose_file);
    args.push("logs".to_string());
    if command.follow {
        args.push("-f".to_string());
    }
    if let Some(tail) = command.tail {
        args.push("--tail".to_string());
        args.push(tail.to_string());
    }
    if let Some(service) = command.service {
        args.push(service);
    }

    if command.follow {
        if global.json {
            bail!("`--json` is not supported with `oc logs` while following output");
        }
        run_compose_command_with_args(&engine, &args, "stream local stack logs")?;
    } else {
        let output = run_compose_capture_output(&engine, &args, "read local stack logs")?;
        if global.json {
            print_json(&serde_json::json!({
                "engine": engine.label(),
                "compose_file": state.compose_file,
                "stdout": output,
            }))?;
        } else {
            print!("{output}");
        }
    }

    Ok(())
}

fn run_restart_command(global: &GlobalOptions, command: RestartCommand) -> Result<()> {
    let (engine, state) = load_local_stack_engine(&global.config_file)?;
    let mut args = compose_base_args(&state.compose_file);
    args.push("restart".to_string());
    if let Some(service) = command.service.clone() {
        args.push(service);
    }
    run_compose_command_with_args(&engine, &args, "restart the local stack")?;

    if global.json {
        print_json(&serde_json::json!({
            "status": "ok",
            "engine": engine.label(),
            "compose_file": state.compose_file,
            "service": command.service,
        }))?;
    } else if let Some(service) = command.service {
        println!("Restarted {service}");
    } else {
        println!("Restarted local stack");
    }

    Ok(())
}

fn run_down_command(global: &GlobalOptions, command: DownCommand) -> Result<()> {
    let (engine, state) = load_local_stack_engine(&global.config_file)?;
    let mut args = compose_base_args(&state.compose_file);
    args.push("down".to_string());
    if command.volumes {
        args.push("-v".to_string());
    }
    run_compose_command_with_args(&engine, &args, "stop the local stack")?;
    let removed_data_paths = if command.volumes {
        remove_local_stack_data(&state)?
    } else {
        Vec::new()
    };

    if global.json {
        print_json(&serde_json::json!({
            "status": "ok",
            "engine": engine.label(),
            "compose_file": state.compose_file,
            "data_dir": state.data_dir,
            "local_data_removed": removed_data_paths,
        }))?;
    } else if command.volumes {
        if removed_data_paths.is_empty() {
            println!(
                "Stopped local stack. No local data directories were present under {}",
                state.data_dir.display()
            );
        } else {
            println!(
                "Stopped local stack and removed local data under {}",
                state.data_dir.display()
            );
        }
    } else {
        println!("Stopped local stack");
    }

    Ok(())
}

fn resolve_container_engine(preference: RunEnginePreference) -> Result<ContainerEngineSelection> {
    let docker = inspect_docker_engine();
    let podman = inspect_podman_engine();

    match preference {
        RunEnginePreference::Auto => {
            if docker.ready {
                return Ok(ContainerEngineSelection {
                    compose: docker.compose.expect("ready docker compose"),
                });
            }
            if podman.ready {
                return Ok(ContainerEngineSelection {
                    compose: podman.compose.expect("ready podman compose"),
                });
            }
            bail!(format_auto_engine_failure(&[docker, podman]));
        }
        RunEnginePreference::Docker => selection_from_inspection(docker),
        RunEnginePreference::Podman => selection_from_inspection(podman),
    }
}

fn selection_from_inspection(inspection: EngineInspection) -> Result<ContainerEngineSelection> {
    if inspection.ready {
        return Ok(ContainerEngineSelection {
            compose: inspection.compose.expect("ready engine has compose"),
        });
    }

    bail!(format_requested_engine_failure(&inspection));
}

fn inspect_docker_engine() -> EngineInspection {
    let docker_exists = command_exists("docker");
    let compose_plugin = if docker_exists {
        probe_command("docker", &["compose", "version"])
    } else {
        CommandProbe::missing_binary()
    };
    let compose_standalone = probe_command("docker-compose", &["version"]);

    if !docker_exists && compose_standalone.missing {
        return EngineInspection {
            preference: RunEnginePreference::Docker,
            compose: None,
            ready: false,
            summary: "Docker was not found on this machine.".to_string(),
            guidance: docker_install_guidance(),
        };
    }

    let compose = if compose_plugin.success {
        Some(ComposeCommandKind::DockerPlugin)
    } else if compose_standalone.success {
        Some(ComposeCommandKind::DockerStandalone)
    } else {
        None
    };

    let Some(compose) = compose else {
        return EngineInspection {
            preference: RunEnginePreference::Docker,
            compose: None,
            ready: false,
            summary: "Docker is installed, but Docker Compose is not available.".to_string(),
            guidance: docker_compose_guidance(),
        };
    };

    if docker_exists {
        let info = probe_command("docker", &["info"]);
        if !info.success {
            return EngineInspection {
                preference: RunEnginePreference::Docker,
                compose: Some(compose),
                ready: false,
                summary: format!(
                    "Docker is installed, but the daemon is not ready{}",
                    format_probe_suffix(&info)
                ),
                guidance: docker_start_guidance(),
            };
        }
    }

    EngineInspection {
        preference: RunEnginePreference::Docker,
        compose: Some(compose),
        ready: true,
        summary: format!("Docker is ready via {}", compose.label()),
        guidance: Vec::new(),
    }
}

fn inspect_podman_engine() -> EngineInspection {
    let podman_exists = command_exists("podman");
    let compose_plugin = if podman_exists {
        probe_command("podman", &["compose", "version"])
    } else {
        CommandProbe::missing_binary()
    };
    let compose_standalone = {
        let preferred = probe_command("podman-compose", &["--version"]);
        if preferred.success || preferred.missing {
            preferred
        } else {
            probe_command("podman-compose", &["version"])
        }
    };

    if !podman_exists && compose_standalone.missing {
        return EngineInspection {
            preference: RunEnginePreference::Podman,
            compose: None,
            ready: false,
            summary: "Podman was not found on this machine.".to_string(),
            guidance: podman_install_guidance(),
        };
    }

    let compose = if compose_plugin.success {
        Some(ComposeCommandKind::PodmanPlugin)
    } else if compose_standalone.success {
        Some(ComposeCommandKind::PodmanStandalone)
    } else {
        None
    };

    let Some(compose) = compose else {
        return EngineInspection {
            preference: RunEnginePreference::Podman,
            compose: None,
            ready: false,
            summary: "Podman is installed, but Compose support is not available.".to_string(),
            guidance: podman_compose_guidance(),
        };
    };

    if podman_exists {
        let info = probe_command("podman", &["info"]);
        if !info.success {
            return EngineInspection {
                preference: RunEnginePreference::Podman,
                compose: Some(compose),
                ready: false,
                summary: format!(
                    "Podman is installed, but it is not ready{}",
                    format_probe_suffix(&info)
                ),
                guidance: podman_start_guidance(),
            };
        }
    }

    EngineInspection {
        preference: RunEnginePreference::Podman,
        compose: Some(compose),
        ready: true,
        summary: format!("Podman is ready via {}", compose.label()),
        guidance: Vec::new(),
    }
}

#[derive(Debug)]
struct CommandProbe {
    success: bool,
    missing: bool,
    detail: Option<String>,
}

impl CommandProbe {
    fn missing_binary() -> Self {
        Self {
            success: false,
            missing: true,
            detail: None,
        }
    }
}

fn probe_command(program: &str, args: &[&str]) -> CommandProbe {
    match ProcessCommand::new(program).args(args).output() {
        Ok(output) => CommandProbe {
            success: output.status.success(),
            missing: false,
            detail: probe_output_detail(&output.stdout, &output.stderr),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => CommandProbe {
            success: false,
            missing: true,
            detail: None,
        },
        Err(error) => CommandProbe {
            success: false,
            missing: false,
            detail: Some(error.to_string()),
        },
    }
}

fn probe_output_detail(stdout: &[u8], stderr: &[u8]) -> Option<String> {
    let stderr = String::from_utf8_lossy(stderr).trim().to_string();
    if !stderr.is_empty() {
        return Some(truncate(&stderr, 160));
    }

    let stdout = String::from_utf8_lossy(stdout).trim().to_string();
    if stdout.is_empty() {
        None
    } else {
        Some(truncate(&stdout, 160))
    }
}

fn format_probe_suffix(probe: &CommandProbe) -> String {
    probe
        .detail
        .as_deref()
        .map(|detail| format!(" ({detail})"))
        .unwrap_or_default()
}

fn command_exists(program: &str) -> bool {
    ProcessCommand::new(program)
        .arg("--version")
        .output()
        .is_ok()
}

fn docker_install_guidance() -> Vec<String> {
    if cfg!(target_os = "macos") {
        vec![
            "Install Docker Desktop: https://www.docker.com/products/docker-desktop/".to_string(),
            "Homebrew alternative: `brew install --cask docker`".to_string(),
            "Open Docker Desktop once after install.".to_string(),
        ]
    } else if cfg!(target_os = "windows") {
        vec![
            "Install Docker Desktop: https://www.docker.com/products/docker-desktop/".to_string(),
            "winget alternative: `winget install -e --id Docker.DockerDesktop`".to_string(),
        ]
    } else {
        vec![
            "Install Docker Engine and the Compose plugin for your distro.".to_string(),
            "Ubuntu/Debian: `sudo apt-get install docker.io docker-compose-plugin`".to_string(),
            "Fedora/RHEL: `sudo dnf install docker docker-compose-plugin`".to_string(),
        ]
    }
}

fn docker_compose_guidance() -> Vec<String> {
    let mut guidance = docker_install_guidance();
    guidance.push("Verify `docker compose version` succeeds.".to_string());
    guidance
}

fn docker_start_guidance() -> Vec<String> {
    if cfg!(target_os = "macos") || cfg!(target_os = "windows") {
        vec![
            "Start Docker Desktop and wait until the engine reports healthy.".to_string(),
            "Verify with `docker info`.".to_string(),
        ]
    } else {
        vec![
            "Start the Docker daemon: `sudo systemctl enable --now docker`".to_string(),
            "If your shell user is not in the docker group, run with sudo or re-login after `sudo usermod -aG docker $USER`.".to_string(),
        ]
    }
}

fn podman_install_guidance() -> Vec<String> {
    if cfg!(target_os = "macos") {
        vec![
            "Install Podman: `brew install podman podman-compose`".to_string(),
            "Initialize the VM once: `podman machine init`".to_string(),
            "Start the VM: `podman machine start`".to_string(),
        ]
    } else if cfg!(target_os = "windows") {
        vec![
            "Install Podman Desktop or Podman CLI: https://podman-desktop.io/".to_string(),
            "winget alternative: `winget install RedHat.Podman`".to_string(),
        ]
    } else {
        vec![
            "Install Podman and podman-compose for your distro.".to_string(),
            "Ubuntu/Debian: `sudo apt-get install podman podman-compose`".to_string(),
            "Fedora/RHEL: `sudo dnf install podman podman-compose`".to_string(),
        ]
    }
}

fn podman_compose_guidance() -> Vec<String> {
    let mut guidance = podman_install_guidance();
    guidance.push(
        "Verify either `podman compose version` or `podman-compose --version` succeeds."
            .to_string(),
    );
    guidance
}

fn podman_start_guidance() -> Vec<String> {
    if cfg!(target_os = "macos") || cfg!(target_os = "windows") {
        vec![
            "Start the Podman VM: `podman machine start`".to_string(),
            "If this is the first run, initialize it with `podman machine init`.".to_string(),
        ]
    } else {
        vec![
            "Verify the installation with `podman info`.".to_string(),
            "If you use the API service explicitly, start it with `podman system service --time=0`.".to_string(),
        ]
    }
}

fn format_requested_engine_failure(inspection: &EngineInspection) -> String {
    let mut message = inspection.summary.clone();
    for step in &inspection.guidance {
        message.push('\n');
        message.push_str(step);
    }
    message
}

fn format_auto_engine_failure(inspections: &[EngineInspection]) -> String {
    let mut message = String::from("No ready container engine found for `oc run`.");
    for inspection in inspections {
        message.push_str(&format!(
            "\n\n{}: {}",
            inspection.preference.as_str(),
            inspection.summary
        ));
        for step in &inspection.guidance {
            message.push_str(&format!("\n- {step}"));
        }
    }
    message
}

fn local_stack_runtime_dir(config_file: &Path) -> PathBuf {
    config_file
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("runtime")
        .join("local-stack")
}

fn public_runtime_dir(config_file: &Path) -> PathBuf {
    config_file
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("runtime")
        .join("public")
}

fn local_stack_state_path(runtime_dir: &Path) -> PathBuf {
    runtime_dir.join("state.json")
}

fn public_tunnel_state_path(runtime_dir: &Path) -> PathBuf {
    runtime_dir.join("state.json")
}

fn default_local_stack_data_dir() -> PathBuf {
    home_dir()
        .map(|dir| dir.join("open-codelabs"))
        .unwrap_or_else(|| PathBuf::from("open-codelabs"))
}

fn default_public_log_file(runtime_dir: &Path, tunnel: PublicTunnelKind) -> PathBuf {
    runtime_dir.join(format!("{}.log", tunnel.as_str()))
}

fn normalize_user_path(path: &Path) -> Result<PathBuf> {
    let raw = path.to_string_lossy();
    if raw == "~" {
        return home_dir().ok_or_else(|| anyhow!("Could not resolve the home directory"));
    }
    if let Some(stripped) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        let home = home_dir().ok_or_else(|| anyhow!("Could not resolve the home directory"))?;
        return Ok(home.join(stripped));
    }
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }

    Ok(env::current_dir()
        .context("Failed to resolve current directory")?
        .join(path))
}

fn ensure_local_stack_directories(data_dir: &Path, postgres: bool) -> Result<()> {
    for path in [
        data_dir.join("data"),
        data_dir.join("uploads"),
        data_dir.join("workspaces"),
    ] {
        fs::create_dir_all(&path)
            .with_context(|| format!("Failed to create {}", path.display()))?;
    }
    if postgres {
        let postgres_dir = data_dir.join("postgres");
        fs::create_dir_all(&postgres_dir)
            .with_context(|| format!("Failed to create {}", postgres_dir.display()))?;
    }
    Ok(())
}

fn remove_local_stack_data(state: &LocalStackState) -> Result<Vec<PathBuf>> {
    let mut removed = Vec::new();
    for path in [
        state.data_dir.join("data"),
        state.data_dir.join("uploads"),
        state.data_dir.join("workspaces"),
        state.data_dir.join("postgres"),
    ] {
        if path.exists() {
            fs::remove_dir_all(&path)
                .with_context(|| format!("Failed to remove {}", path.display()))?;
            removed.push(path);
        }
    }

    if state.data_dir.exists() && state.data_dir.read_dir()?.next().is_none() {
        fs::remove_dir(&state.data_dir)
            .with_context(|| format!("Failed to remove {}", state.data_dir.display()))?;
    }

    Ok(removed)
}

fn render_local_stack_compose(
    command: &RunCommand,
    data_dir: &Path,
    postgres_data_dir: &Path,
) -> String {
    let backend_image = format!(
        "{}/{}/open-codelabs-backend:{}",
        command.image_registry.trim_end_matches('/'),
        command.image_namespace,
        command.image_tag
    );
    let frontend_image = format!(
        "{}/{}/open-codelabs-frontend:{}",
        command.image_registry.trim_end_matches('/'),
        command.image_namespace,
        command.image_tag
    );
    let database_url = if command.postgres {
        "postgresql://postgres:postgres@postgres:5432/open_codelabs".to_string()
    } else {
        "sqlite:/app/data/sqlite.db?mode=rwc".to_string()
    };
    let cors_allowed_origins = format!(
        "http://localhost:{0},http://127.0.0.1:{0}",
        command.frontend_port
    );
    let backend_depends_on = if command.postgres {
        "    depends_on:\n      postgres:\n        condition: service_healthy\n"
    } else {
        ""
    };
    let postgres_service = if command.postgres {
        format!(
            r#"
  postgres:
    image: {}
    container_name: {}
    environment:
      POSTGRES_DB: {}
      POSTGRES_USER: {}
      POSTGRES_PASSWORD: {}
    volumes:
      - {}:/var/lib/postgresql/data
    healthcheck:
      test:
        [
          "CMD-SHELL",
          "pg_isready -U postgres -d open_codelabs",
        ]
      interval: 10s
      timeout: 5s
      retries: 5
      start_period: 5s
"#,
            yaml_string("postgres:16-alpine"),
            yaml_string("open-codelabs-postgres"),
            yaml_string("open_codelabs"),
            yaml_string("postgres"),
            yaml_string("postgres"),
            yaml_string(&compose_host_path(postgres_data_dir)),
        )
    } else {
        String::new()
    };

    format!(
        r#"services:
  backend:
    image: {}
    container_name: {}
    ports:
      - {}
    environment:
      DATABASE_URL: {}
      ADMIN_ID: {}
      ADMIN_PW: {}
      AUTH_SECRETS: {}
      AUTH_ISSUER: {}
      AUTH_AUDIENCE: {}
      COOKIE_SECURE: {}
      COOKIE_SAMESITE: {}
      TRUST_PROXY: {}
      CORS_ALLOWED_ORIGINS: {}
    volumes:
      - {}:/app/data
      - {}:/app/static/uploads
      - {}:/app/workspaces
{}
  frontend:
    image: {}
    container_name: {}
    ports:
      - {}
    environment:
      VITE_API_URL: {}
      VITE_ADMIN_ENCRYPTION_PASSWORD: {}
      VITE_ADMIN_ID: {}
      VITE_ADMIN_PW: {}
      PORT: {}
      HOST: {}
    depends_on:
      - backend
{}"#,
        yaml_string(&backend_image),
        yaml_string("open-codelabs-backend"),
        yaml_string(&format!("{}:8080", command.backend_port)),
        yaml_string(&database_url),
        yaml_string(&command.admin_id),
        yaml_string(&command.admin_pw),
        yaml_string(&command.admin_pw),
        yaml_string("open-codelabs"),
        yaml_string("open-codelabs"),
        yaml_string("false"),
        yaml_string("lax"),
        yaml_string("false"),
        yaml_string(&cors_allowed_origins),
        yaml_string(&compose_host_path(&data_dir.join("data"))),
        yaml_string(&compose_host_path(&data_dir.join("uploads"))),
        yaml_string(&compose_host_path(&data_dir.join("workspaces"))),
        backend_depends_on,
        yaml_string(&frontend_image),
        yaml_string("open-codelabs-frontend"),
        yaml_string(&format!(
            "{}:{}",
            command.frontend_port, command.frontend_port
        )),
        yaml_string("http://backend:8080"),
        yaml_string(&command.admin_pw),
        yaml_string(&command.admin_id),
        yaml_string(&command.admin_pw),
        yaml_string(&command.frontend_port.to_string()),
        yaml_string("0.0.0.0"),
        postgres_service,
    )
}

fn yaml_string(value: &str) -> String {
    serde_json::to_string(value).expect("JSON string literal")
}

fn compose_host_path(path: &Path) -> String {
    let display = path.display().to_string();
    compose_host_path_for_os(&display, cfg!(target_os = "windows"))
}

fn format_shell_arg(arg: &str) -> String {
    format_shell_arg_for_os(arg, cfg!(target_os = "windows"))
}

fn compose_host_path_for_os(display: &str, windows_style: bool) -> String {
    if windows_style || display.contains(":\\") {
        display.replace('\\', "/")
    } else {
        display.to_string()
    }
}

fn format_shell_arg_for_os(arg: &str, windows_style: bool) -> String {
    let needs_quotes = arg.is_empty()
        || arg.chars().any(|ch| {
            ch.is_whitespace() || matches!(ch, '"' | '\'' | '&' | '|' | '<' | '>' | '(' | ')' | ';')
        });

    if !needs_quotes {
        return arg.to_string();
    }

    if windows_style {
        format!("\"{}\"", arg.replace('"', "\\\""))
    } else {
        format!("'{}'", arg.replace('\'', "'\"'\"'"))
    }
}

fn save_local_stack_state(runtime_dir: &Path, state: &LocalStackState) -> Result<()> {
    let path = local_stack_state_path(runtime_dir);
    let raw =
        serde_json::to_string_pretty(state).context("Failed to serialize local stack state")?;
    fs::write(&path, raw).with_context(|| format!("Failed to write {}", path.display()))?;
    secure_runtime_file(&path)?;
    Ok(())
}

fn save_public_tunnel_state(runtime_dir: &Path, state: &PublicTunnelState) -> Result<()> {
    let path = public_tunnel_state_path(runtime_dir);
    let raw =
        serde_json::to_string_pretty(state).context("Failed to serialize public tunnel state")?;
    fs::write(&path, raw).with_context(|| format!("Failed to write {}", path.display()))?;
    secure_runtime_file(&path)?;
    Ok(())
}

fn load_local_stack_state(config_file: &Path) -> Result<LocalStackState> {
    let runtime_dir = local_stack_runtime_dir(config_file);
    let state_path = local_stack_state_path(&runtime_dir);
    if state_path.exists() {
        let raw = fs::read_to_string(&state_path)
            .with_context(|| format!("Failed to read {}", state_path.display()))?;
        return serde_json::from_str(&raw)
            .with_context(|| format!("Failed to parse {}", state_path.display()));
    }

    let compose_file = runtime_dir.join("compose.yml");
    if compose_file.exists() {
        return Ok(LocalStackState {
            engine: RunEnginePreference::Auto,
            compose_file,
            runtime_dir,
            data_dir: default_local_stack_data_dir(),
            frontend_url: "http://localhost:5173".to_string(),
            backend_url: "http://localhost:8080".to_string(),
            admin_url: "http://localhost:5173/login".to_string(),
            admin_id: "admin".to_string(),
            postgres: false,
        });
    }

    bail!(
        "No local stack runtime found. Run `{} run` first.",
        program_name()
    );
}

fn load_public_tunnel_state(config_file: &Path) -> Result<PublicTunnelState> {
    let runtime_dir = public_runtime_dir(config_file);
    let state_path = public_tunnel_state_path(&runtime_dir);
    let raw = fs::read_to_string(&state_path)
        .with_context(|| format!("Failed to read {}", state_path.display()))?;
    serde_json::from_str(&raw).with_context(|| format!("Failed to parse {}", state_path.display()))
}

fn clear_public_tunnel_state(config_file: &Path) -> Result<()> {
    let runtime_dir = public_runtime_dir(config_file);
    let state_path = public_tunnel_state_path(&runtime_dir);
    if state_path.exists() {
        fs::remove_file(&state_path)
            .with_context(|| format!("Failed to remove {}", state_path.display()))?;
    }
    Ok(())
}

fn load_local_stack_engine(
    config_file: &Path,
) -> Result<(ContainerEngineSelection, LocalStackState)> {
    let state = load_local_stack_state(config_file)?;
    let engine = resolve_container_engine(state.engine)?;
    Ok((engine, state))
}

fn resolve_public_port(config_file: &Path, explicit: Option<u16>) -> Result<u16> {
    if let Some(port) = explicit {
        return Ok(port);
    }

    if let Ok(state) = load_local_stack_state(config_file) {
        if let Ok(url) = url::Url::parse(&state.frontend_url) {
            if let Some(port) = url.port_or_known_default() {
                return Ok(port);
            }
        }
    }

    Ok(5173)
}

fn ensure_public_tunnel_available(tunnel: PublicTunnelKind) -> Result<()> {
    let (program, args, install_hint): (&str, &[&str], &[&str]) = match tunnel {
        PublicTunnelKind::Ngrok => (
            "ngrok",
            &["version"],
            &[
                "Install ngrok from https://ngrok.com/download or via package manager.",
                "After install, verify `ngrok version` succeeds.",
            ],
        ),
        PublicTunnelKind::Bore => (
            "bore",
            &["--version"],
            &[
                "Install Bore CLI, for example `cargo install bore-cli`.",
                "After install, verify `bore --version` succeeds.",
            ],
        ),
        PublicTunnelKind::Cloudflare => (
            "cloudflared",
            &["--version"],
            &[
                "Install cloudflared: https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/",
                "After install, verify `cloudflared --version` succeeds.",
            ],
        ),
    };

    let probe = probe_command(program, args);
    if probe.success {
        return Ok(());
    }

    let mut message = format!(
        "{} is required for `{} public up --{}`.",
        program,
        program_name(),
        tunnel.as_str()
    );
    if let Some(detail) = probe.detail {
        message.push_str(&format!(" {detail}"));
    }
    for hint in install_hint {
        message.push_str(&format!("\n- {hint}"));
    }
    bail!(message);
}

fn build_public_tunnel_command(tunnel: PublicTunnelKind, port: u16) -> ProcessCommand {
    match tunnel {
        PublicTunnelKind::Ngrok => {
            let mut command = ProcessCommand::new("ngrok");
            command.args(["http", &port.to_string(), "--log=stdout"]);
            command
        }
        PublicTunnelKind::Bore => {
            let mut command = ProcessCommand::new("bore");
            command.args(["local", &port.to_string(), "--to", "bore.pub"]);
            command
        }
        PublicTunnelKind::Cloudflare => {
            let mut command = ProcessCommand::new("cloudflared");
            command.args([
                "tunnel",
                "--url",
                &format!("http://localhost:{port}"),
                "--no-autoupdate",
            ]);
            command
        }
    }
}

fn format_process_command(command: &ProcessCommand) -> String {
    let mut parts = vec![format_shell_arg(&command.get_program().to_string_lossy())];
    parts.extend(
        command
            .get_args()
            .map(|arg| format_shell_arg(&arg.to_string_lossy())),
    );
    parts.join(" ")
}

fn compose_base_args(compose_path: &Path) -> Vec<String> {
    vec![
        "--project-name".to_string(),
        "open-codelabs".to_string(),
        "-f".to_string(),
        compose_path.display().to_string(),
    ]
}

fn run_compose_command(
    engine: &ContainerEngineSelection,
    base_args: &[String],
    extra_args: &[String],
    action: &str,
) -> Result<()> {
    let mut args = base_args.to_vec();
    args.extend(extra_args.iter().cloned());
    run_compose_command_with_args(engine, &args, action)
}

fn run_compose_command_with_args(
    engine: &ContainerEngineSelection,
    args: &[String],
    action: &str,
) -> Result<()> {
    let mut command = engine.compose.build_command();
    command.args(args);
    let status = command
        .status()
        .with_context(|| format!("Failed to invoke {} to {action}", engine.label()))?;
    if !status.success() {
        bail!(
            "{} failed to {action} (exit status {status})",
            engine.label()
        );
    }
    Ok(())
}

fn run_compose_capture_output(
    engine: &ContainerEngineSelection,
    args: &[String],
    action: &str,
) -> Result<String> {
    let output = engine
        .compose
        .build_command()
        .args(args)
        .output()
        .with_context(|| format!("Failed to invoke {} to {action}", engine.label()))?;
    if !output.status.success() {
        let detail = probe_output_detail(&output.stdout, &output.stderr)
            .unwrap_or_else(|| "no additional output".to_string());
        bail!("{} failed to {action}: {}", engine.label(), detail);
    }

    let mut text = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.trim().is_empty() {
        text.push_str(&stderr);
    }
    Ok(text)
}

fn format_compose_command(
    engine: &ContainerEngineSelection,
    base_args: &[String],
    extra_args: &[String],
) -> String {
    let mut args = base_args.to_vec();
    args.extend(extra_args.iter().cloned());
    engine.compose.format_command(&args)
}

async fn resolve_public_url(
    tunnel: PublicTunnelKind,
    _port: u16,
    log_file: &Path,
) -> Option<String> {
    for _ in 0..20 {
        if let Some(url) = resolve_public_url_once(tunnel, log_file).await {
            return Some(url);
        }
        tokio::time::sleep(Duration::from_millis(750)).await;
    }

    resolve_public_url_once(tunnel, log_file).await
}

async fn resolve_public_url_once(tunnel: PublicTunnelKind, log_file: &Path) -> Option<String> {
    if matches!(tunnel, PublicTunnelKind::Ngrok) {
        if let Some(url) = fetch_ngrok_public_url().await {
            return Some(url);
        }
    }

    let contents = fs::read_to_string(log_file).ok()?;
    extract_public_url_from_logs(tunnel, &contents)
}

async fn fetch_ngrok_public_url() -> Option<String> {
    #[derive(Deserialize)]
    struct NgrokApiResponse {
        tunnels: Vec<NgrokTunnel>,
    }

    #[derive(Deserialize)]
    struct NgrokTunnel {
        public_url: String,
    }

    let response = reqwest::get("http://127.0.0.1:4040/api/tunnels")
        .await
        .ok()?;
    let payload: NgrokApiResponse = response.json().await.ok()?;
    payload
        .tunnels
        .into_iter()
        .map(|tunnel| tunnel.public_url)
        .find(|url| url.starts_with("https://"))
}

fn extract_public_url_from_logs(tunnel: PublicTunnelKind, contents: &str) -> Option<String> {
    let urls = extract_http_like_tokens(contents);
    match tunnel {
        PublicTunnelKind::Ngrok => urls
            .into_iter()
            .find(|url| url.starts_with("https://") && url.contains("ngrok")),
        PublicTunnelKind::Cloudflare => urls
            .into_iter()
            .find(|url| url.starts_with("https://") && url.contains("trycloudflare.com"))
            .or_else(|| {
                extract_http_like_tokens(contents)
                    .into_iter()
                    .find(|url| url.starts_with("https://"))
            }),
        PublicTunnelKind::Bore => {
            extract_bore_endpoint(contents).map(|endpoint| format!("http://{endpoint}"))
        }
    }
}

fn extract_http_like_tokens(contents: &str) -> Vec<String> {
    contents
        .split_whitespace()
        .filter_map(|token| sanitize_public_token(token))
        .filter(|token| token.starts_with("http://") || token.starts_with("https://"))
        .collect()
}

fn extract_bore_endpoint(contents: &str) -> Option<String> {
    contents
        .split_whitespace()
        .filter_map(|token| sanitize_public_token(token))
        .find(|token| {
            token.contains(':')
                && !token.starts_with("http://")
                && !token.starts_with("https://")
                && (token.contains("bore.pub") || token.contains("bore"))
        })
}

fn sanitize_public_token(token: &str) -> Option<String> {
    let trimmed = token.trim_matches(|ch: char| {
        matches!(
            ch,
            '"' | '\'' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '.'
        )
    });
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn print_run_output(output: &RunOutput) {
    println!("Started Open Codelabs with {}", output.engine);
    println!("facilitator: {}", output.admin_url);
    println!("attendee: {}", output.attendee_url);
    println!("api: {}", output.backend_url);
    println!("admin_id: {}", output.admin_id);
    println!("admin_password: {}", output.admin_password_hint);
    println!(
        "postgres: {}",
        if output.postgres {
            "enabled"
        } else {
            "disabled"
        }
    );
    println!("runtime_dir: {}", output.runtime_dir.display());
    println!("compose_file: {}", output.compose_file.display());
    println!("compose: {}", output.compose_command);
    println!("logs: {}", output.logs_command);
    println!("stop: {}", output.stop_command);
    println!(
        "next: {} connect add --name local --url {} --runtime backend --activate",
        program_name(),
        output.backend_url
    );
    println!("next: {} auth login", program_name());
}

fn print_public_tunnel_output(output: &PublicTunnelOutput) {
    println!("Started {} public tunnel", output.tunnel);
    println!("port: {}", output.port);
    println!("pid: {}", output.pid);
    if let Some(url) = output.public_url.as_deref() {
        println!("public_url: {url}");
    } else {
        println!("public_url: pending");
    }
    if let Some(url) = output.attendee_url.as_deref() {
        println!("attendee_url: {url}");
    }
    if let Some(url) = output.admin_url.as_deref() {
        println!("admin_url: {url}");
    }
    if let Some(url) = output.api_url.as_deref() {
        println!("api_url: {url}");
    }
    println!("log_file: {}", output.log_file.display());
    println!("command: {}", output.command);
}

fn print_public_tunnel_status(status: &PublicTunnelStatusOutput) {
    println!("active: {}", status.active);
    println!(
        "process_running: {}",
        if status.process_running { "yes" } else { "no" }
    );
    if let Some(tunnel) = status.tunnel.as_deref() {
        println!("tunnel: {tunnel}");
    }
    if let Some(port) = status.port {
        println!("port: {port}");
    }
    if let Some(pid) = status.pid {
        println!("pid: {pid}");
    }
    if let Some(url) = status.public_url.as_deref() {
        println!("public_url: {url}");
    }
    if let Some(url) = status.attendee_url.as_deref() {
        println!("attendee_url: {url}");
    }
    if let Some(url) = status.admin_url.as_deref() {
        println!("admin_url: {url}");
    }
    if let Some(url) = status.api_url.as_deref() {
        println!("api_url: {url}");
    }
    if let Some(path) = status.log_file.as_deref() {
        println!("log_file: {}", path.display());
    }
    if let Some(command) = status.command.as_deref() {
        println!("command: {command}");
    }
    if let Some(note) = status.note.as_deref() {
        println!("note: {note}");
    }
}

#[cfg(unix)]
fn secure_runtime_directory(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .with_context(|| format!("Failed to secure {}", path.display()))?;
    Ok(())
}

#[cfg(not(unix))]
fn secure_runtime_directory(_path: &Path) -> Result<()> {
    Ok(())
}

#[cfg(unix)]
fn secure_runtime_file(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .with_context(|| format!("Failed to secure {}", path.display()))?;
    Ok(())
}

#[cfg(not(unix))]
fn secure_runtime_file(_path: &Path) -> Result<()> {
    Ok(())
}

#[cfg(unix)]
fn process_is_running(pid: u32) -> bool {
    ProcessCommand::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(windows)]
fn process_is_running(pid: u32) -> bool {
    ProcessCommand::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}")])
        .output()
        .ok()
        .map(|output| {
            if !output.status.success() {
                return false;
            }
            let text = String::from_utf8_lossy(&output.stdout);
            text.lines()
                .any(|line| line.contains(&pid.to_string()) && line.contains(".exe"))
        })
        .unwrap_or(false)
}

#[cfg(not(any(unix, windows)))]
fn process_is_running(_pid: u32) -> bool {
    true
}

#[cfg(unix)]
fn stop_process(pid: u32) -> Result<()> {
    let status = ProcessCommand::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .with_context(|| format!("Failed to stop process {pid}"))?;
    if !status.success() {
        bail!("Failed to stop process {pid} (exit status {status})");
    }
    Ok(())
}

#[cfg(windows)]
fn stop_process(pid: u32) -> Result<()> {
    let status = ProcessCommand::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .status()
        .with_context(|| format!("Failed to stop process {pid}"))?;
    if !status.success() {
        bail!("Failed to stop process {pid} (exit status {status})");
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn stop_process(_pid: u32) -> Result<()> {
    bail!("Stopping tunnel processes is not supported on this platform");
}

fn load_api_client(global: &GlobalOptions) -> Result<ApiClient> {
    let (client, _, _) = load_api_client_with_session(global)?;
    Ok(client)
}

fn load_api_client_with_session(
    global: &GlobalOptions,
) -> Result<(ApiClient, PathBuf, Option<StoredSession>)> {
    let config = load_config(&global.config_file)?;
    let active_profile = resolve_active_profile(global, &config)?;
    let session_file = resolve_session_file(global, active_profile.as_ref());
    let session =
        if session_file.exists() {
            Some(load_session(&session_file).with_context(|| {
                format!("Failed to load saved session {}", session_file.display())
            })?)
        } else {
            None
        };
    let base_url = resolve_base_url(
        global.base_url.as_deref(),
        active_profile.as_ref().map(|(_, profile)| profile),
        session.as_ref(),
    );
    let client = ApiClient::new(base_url, session.clone())?;
    Ok((client, session_file, session))
}

async fn build_auth_status(global: &GlobalOptions) -> Result<AuthStatusOutput> {
    let config = load_config(&global.config_file)?;
    let active_profile = resolve_active_profile(global, &config)?;
    let session_file = resolve_session_file(global, active_profile.as_ref());
    let base_url = resolve_base_url(
        global.base_url.as_deref(),
        active_profile.as_ref().map(|(_, profile)| profile),
        None,
    );

    if !session_file.exists() {
        return Ok(AuthStatusOutput {
            authenticated: false,
            profile: active_profile.map(|(name, _)| name),
            base_url,
            session_file,
            subject: None,
            role: None,
            codelab_id: None,
            expires_at: None,
            error: None,
        });
    }

    let session = load_session(&session_file)?;
    let base_url = resolve_base_url(
        global.base_url.as_deref(),
        active_profile.as_ref().map(|(_, profile)| profile),
        Some(&session),
    );
    let client = ApiClient::new(base_url.clone(), Some(session.clone()))?;
    match client.session().await {
        Ok(snapshot) => {
            let mut updated = session;
            updated.apply_snapshot(&snapshot);
            save_session(&session_file, &updated)?;
            Ok(AuthStatusOutput {
                authenticated: true,
                profile: active_profile.map(|(name, _)| name),
                base_url,
                session_file,
                subject: Some(snapshot.sub),
                role: Some(snapshot.role),
                codelab_id: snapshot.codelab_id,
                expires_at: Some(snapshot.exp),
                error: None,
            })
        }
        Err(error) => Ok(AuthStatusOutput {
            authenticated: false,
            profile: active_profile.map(|(name, _)| name),
            base_url,
            session_file,
            subject: session.sub,
            role: session.role,
            codelab_id: session.codelab_id,
            expires_at: session.exp,
            error: Some(error.to_string()),
        }),
    }
}

async fn build_connect_status(global: &GlobalOptions) -> Result<ConnectStatusOutput> {
    let config = load_config(&global.config_file)?;
    let active_profile = resolve_active_profile(global, &config)?;
    let session_file = resolve_session_file(global, active_profile.as_ref());
    let base_url = resolve_base_url(
        global.base_url.as_deref(),
        active_profile.as_ref().map(|(_, profile)| profile),
        None,
    );
    let runtime_preference = active_profile
        .as_ref()
        .map(|(_, profile)| profile.runtime)
        .unwrap_or(RuntimePreference::Auto);

    let client = ApiClient::new(base_url.clone(), None)?;
    let probe = if matches!(
        runtime_preference,
        RuntimePreference::Auto | RuntimePreference::Backend
    ) {
        match client.cli_runtime().await {
            Ok(info) => (Some(info), true, None),
            Err(error) => (
                static_runtime_info(runtime_preference),
                false,
                Some(error.to_string()),
            ),
        }
    } else {
        (
            static_runtime_info(runtime_preference),
            false,
            Some("This runtime does not expose the backend CLI probe endpoint.".to_string()),
        )
    };

    let (runtime_info, reachable, probe_error) = probe;
    Ok(ConnectStatusOutput {
        profile: active_profile.map(|(name, _)| name),
        base_url,
        session_file,
        runtime_preference: runtime_preference.as_str().to_string(),
        runtime: runtime_info
            .as_ref()
            .map(|info| info.runtime.clone())
            .unwrap_or_else(|| "unknown".to_string()),
        version: runtime_info.as_ref().map(|info| info.version.clone()),
        reachable,
        auth_methods: runtime_info
            .as_ref()
            .map(|info| info.auth_methods.clone())
            .unwrap_or_default(),
        capabilities: runtime_info
            .map(|info| info.capabilities)
            .unwrap_or_else(empty_capabilities),
        probe_error,
    })
}

fn open_browser(url: &str) -> Result<()> {
    let status = if cfg!(target_os = "macos") {
        ProcessCommand::new("open").arg(url).status()
    } else if cfg!(target_os = "windows") {
        ProcessCommand::new("cmd")
            .args(["/C", "start", "", url])
            .status()
    } else {
        ProcessCommand::new("xdg-open").arg(url).status()
    }
    .with_context(|| format!("Failed to launch browser for {url}"))?;

    if !status.success() {
        bail!("Browser launcher exited with status {status}");
    }
    Ok(())
}

fn interactive_terminal_available() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

fn ensure_interactive_terminal(command: &str) -> Result<()> {
    if interactive_terminal_available() {
        Ok(())
    } else {
        bail!("{command} requires an interactive terminal");
    }
}

fn prompt_theme() -> ColorfulTheme {
    ColorfulTheme::default()
}

fn prompt_line(label: &str, default: Option<&str>) -> Result<String> {
    let theme = prompt_theme();
    let mut input = Input::<String>::with_theme(&theme).with_prompt(label.to_string());
    if let Some(default) = default {
        input = input.default(default.to_string());
    }
    input = input.validate_with(|value: &String| -> std::result::Result<(), &str> {
        if value.trim().is_empty() {
            Err("A value is required.")
        } else {
            Ok(())
        }
    });

    input
        .interact_text()
        .map(|value| value.trim().to_string())
        .context("Failed to read interactive input")
}

fn prompt_select(label: &str, options: &[&str], default: usize) -> Result<usize> {
    let theme = prompt_theme();
    Select::with_theme(&theme)
        .with_prompt(label.to_string())
        .items(options)
        .default(default.min(options.len().saturating_sub(1)))
        .interact()
        .context("Failed to read interactive input")
}

fn prompt_multi_select(label: &str, options: &[&str], defaults: &[bool]) -> Result<Vec<usize>> {
    let theme = prompt_theme();
    MultiSelect::with_theme(&theme)
        .with_prompt(label.to_string())
        .items(options)
        .defaults(defaults)
        .interact()
        .context("Failed to read interactive input")
}

fn prompt_password(label: &str) -> Result<String> {
    let theme = prompt_theme();
    let value = Password::with_theme(&theme)
        .with_prompt(label.to_string())
        .interact()
        .context("Failed to read interactive input")?;

    if value.trim().is_empty() {
        bail!("A value is required.");
    }
    Ok(value)
}

fn prompt_optional_password(label: &str) -> Result<Option<String>> {
    let theme = prompt_theme();
    let value = Password::with_theme(&theme)
        .with_prompt(label.to_string())
        .allow_empty_password(true)
        .interact()
        .context("Failed to read interactive input")?;

    if value.is_empty() {
        Ok(None)
    } else {
        Ok(Some(value))
    }
}

fn prompt_u16(label: &str, default: u16) -> Result<u16> {
    loop {
        let default_text = default.to_string();
        let value = prompt_line(label, Some(&default_text))?;
        match value.parse::<u16>() {
            Ok(parsed) => return Ok(parsed),
            Err(_) => eprintln!("Enter a valid port number."),
        }
    }
}

fn prompt_path(label: &str, default: &Path) -> Result<PathBuf> {
    let default_text = default.display().to_string();
    let value = prompt_line(label, Some(&default_text))?;
    Ok(PathBuf::from(value))
}

fn prompt_connect_use_name(config: &CliConfig) -> Result<String> {
    ensure_interactive_terminal("`oc connect use`")?;

    if config.profiles.is_empty() {
        bail!("No saved profiles. Run `oc connect add` first.");
    }

    let mut names = config.profiles.keys().cloned().collect::<Vec<_>>();
    names.sort();
    let items = names.iter().map(String::as_str).collect::<Vec<_>>();
    let default = config
        .current_profile
        .as_deref()
        .and_then(|current| names.iter().position(|name| name == current))
        .unwrap_or(0);
    let index = prompt_select("Select the profile to activate", &items, default)?;
    Ok(names[index].clone())
}

fn run_command_uses_custom_credentials(command: &RunCommand) -> bool {
    let defaults = default_run_command();
    command.admin_id != defaults.admin_id || command.admin_pw != defaults.admin_pw
}

fn run_command_uses_custom_ports(command: &RunCommand) -> bool {
    command.frontend_port != 5173 || command.backend_port != 8080
}

fn run_command_uses_custom_image_source(command: &RunCommand) -> bool {
    command.image_registry != "ghcr.io"
        || command.image_namespace != "jaichangpark"
        || command.image_tag != "latest"
}

fn prompt_runtime_preference(default: RuntimePreference) -> Result<RuntimePreference> {
    let choice = prompt_select(
        "Select the runtime profile",
        &["Auto-detect", "Backend", "Firebase", "Supabase"],
        match default {
            RuntimePreference::Auto => 0,
            RuntimePreference::Backend => 1,
            RuntimePreference::Firebase => 2,
            RuntimePreference::Supabase => 3,
        },
    )?;

    Ok(match choice {
        0 => RuntimePreference::Auto,
        1 => RuntimePreference::Backend,
        2 => RuntimePreference::Firebase,
        3 => RuntimePreference::Supabase,
        _ => unreachable!("invalid runtime preference"),
    })
}

fn prompt_run_engine(default: RunEnginePreference) -> Result<RunEnginePreference> {
    let choice = prompt_select(
        "Select the container engine",
        &["Auto-detect", "Docker", "Podman"],
        match default {
            RunEnginePreference::Auto => 0,
            RunEnginePreference::Docker => 1,
            RunEnginePreference::Podman => 2,
        },
    )?;

    Ok(match choice {
        0 => RunEnginePreference::Auto,
        1 => RunEnginePreference::Docker,
        2 => RunEnginePreference::Podman,
        _ => unreachable!("invalid engine selection"),
    })
}

fn default_run_command() -> RunCommand {
    RunCommand {
        engine: RunEnginePreference::Auto,
        postgres: false,
        pull: false,
        open: false,
        admin_id: env::var("OPEN_CODELABS_ADMIN_ID")
            .ok()
            .unwrap_or_else(|| "admin".to_string()),
        admin_pw: env::var("OPEN_CODELABS_ADMIN_PW")
            .ok()
            .unwrap_or_else(|| "admin".to_string()),
        data_dir: None,
        frontend_port: 5173,
        backend_port: 8080,
        image_registry: "ghcr.io".to_string(),
        image_namespace: "jaichangpark".to_string(),
        image_tag: "latest".to_string(),
    }
}

fn prompt_run_command(
    mut command: RunCommand,
    prefer_open_after_start: bool,
) -> Result<RunCommand> {
    ensure_interactive_terminal("`oc run --interactive`")?;

    println!("Open Codelabs local stack setup");
    println!("Use arrows to move, Space to toggle options, and Enter to continue.\n");

    command.engine = prompt_run_engine(command.engine)?;

    let startup_defaults = [
        command.postgres,
        command.pull,
        command.open || prefer_open_after_start,
    ];
    let startup_options = prompt_multi_select(
        "Choose startup options",
        &[
            "Use the bundled PostgreSQL container",
            "Pull the latest published images before startup",
            "Open the workshop UI in a browser after startup",
        ],
        &startup_defaults,
    )?;
    command.postgres = startup_options.contains(&0);
    command.pull = startup_options.contains(&1);
    command.open = startup_options.contains(&2);

    let advanced_defaults = [
        run_command_uses_custom_credentials(&command),
        run_command_uses_custom_ports(&command),
        command.data_dir.is_some(),
        run_command_uses_custom_image_source(&command),
    ];
    let advanced_options = prompt_multi_select(
        "Choose which settings to review",
        &[
            "Admin credentials",
            "Ports",
            "Host data directory",
            "Container image source",
        ],
        &advanced_defaults,
    )?;

    if advanced_options.contains(&0) {
        command.admin_id = prompt_line("Admin username", Some(&command.admin_id))?;
        if let Some(password) =
            prompt_optional_password("Admin password (leave blank to keep the current value)")?
        {
            command.admin_pw = password;
        }
    }

    if advanced_options.contains(&1) {
        command.frontend_port = prompt_u16("Frontend port", command.frontend_port)?;
        command.backend_port = prompt_u16("Backend port", command.backend_port)?;
    }

    if advanced_options.contains(&2) {
        let default_data_dir = command
            .data_dir
            .clone()
            .unwrap_or_else(default_local_stack_data_dir);
        command.data_dir = Some(prompt_path("Host data directory", &default_data_dir)?);
    }

    if advanced_options.contains(&3) {
        command.image_registry = prompt_line("Image registry", Some(&command.image_registry))?;
        command.image_namespace = prompt_line("Image namespace", Some(&command.image_namespace))?;
        command.image_tag = prompt_line("Image tag", Some(&command.image_tag))?;
    }

    Ok(command)
}

fn prompt_connect_add(
    name: Option<String>,
    url: Option<String>,
    runtime: RuntimePreference,
    activate: bool,
) -> Result<(String, String, RuntimePreference, bool)> {
    ensure_interactive_terminal("`oc connect add --interactive`")?;

    println!("Open Codelabs connection setup");
    println!("Use arrows to move, Space to toggle options, and Enter to continue.\n");

    let url = prompt_line(
        "Server URL",
        Some(url.as_deref().unwrap_or("http://localhost:8080")),
    )?;
    let suggested_name = name.unwrap_or_else(|| suggest_profile_name_from_url(&url));
    let name = prompt_line("Profile name", Some(&suggested_name))?;
    let runtime = prompt_runtime_preference(runtime)?;
    let connect_options = prompt_multi_select(
        "Choose connection options",
        &["Make this the current profile"],
        &[activate],
    )?;
    let activate = connect_options.contains(&0);

    Ok((name, url, runtime, activate))
}

fn prompt_auth_login_command(mut command: AuthLoginCommand) -> Result<AuthLoginCommand> {
    ensure_interactive_terminal("`oc auth login --interactive`")?;

    println!("Open Codelabs browser authentication");
    println!("Use arrows to move and Enter to continue.\n");

    let choice = prompt_select(
        "Choose how to start the browser login flow",
        &[
            "Open the login page in my browser automatically",
            "Print the login URL without opening a browser",
        ],
        if command.no_open { 1 } else { 0 },
    )?;
    command.no_open = choice == 1;
    Ok(command)
}

fn suggest_profile_name_from_url(url: &str) -> String {
    let parsed = match url::Url::parse(url) {
        Ok(parsed) => parsed,
        Err(_) => return "local".to_string(),
    };

    match parsed.host_str() {
        Some("localhost") | Some("127.0.0.1") => match parsed.port() {
            Some(port) if port != 8080 => format!("local-{port}"),
            _ => "local".to_string(),
        },
        Some(host) => host
            .split('.')
            .next()
            .filter(|value| !value.is_empty())
            .unwrap_or("server")
            .to_string(),
        None => "server".to_string(),
    }
}

async fn load_steps_payload(path: &Path) -> Result<UpdateStepsPayload> {
    let raw = tokio::fs::read_to_string(path)
        .await
        .with_context(|| format!("Failed to read {}", path.display()))?;
    let value: Value = serde_json::from_str(&raw)
        .with_context(|| format!("Failed to parse JSON from {}", path.display()))?;

    if value.get("steps").is_some() {
        return serde_json::from_value(value)
            .with_context(|| format!("Invalid steps payload in {}", path.display()));
    }

    let steps: Vec<CreateStep> = serde_json::from_value(value)
        .with_context(|| format!("Invalid steps array in {}", path.display()))?;
    Ok(UpdateStepsPayload { steps })
}

async fn load_json_file<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let raw = tokio::fs::read_to_string(path)
        .await
        .with_context(|| format!("Failed to read {}", path.display()))?;
    serde_json::from_str(&raw)
        .with_context(|| format!("Failed to parse JSON from {}", path.display()))
}

async fn load_quiz_submission_payload(path: &Path) -> Result<QuizSubmissionPayload> {
    let raw = tokio::fs::read_to_string(path)
        .await
        .with_context(|| format!("Failed to read {}", path.display()))?;
    let value: Value = serde_json::from_str(&raw)
        .with_context(|| format!("Failed to parse JSON from {}", path.display()))?;

    if value.get("submissions").is_some() {
        return serde_json::from_value(value)
            .with_context(|| format!("Invalid quiz submission payload in {}", path.display()));
    }

    let submissions = serde_json::from_value(value)
        .with_context(|| format!("Invalid quiz submission array in {}", path.display()))?;
    Ok(QuizSubmissionPayload { submissions })
}

async fn load_workspace_files(path: &Path) -> Result<Vec<WorkspaceFile>> {
    let raw = tokio::fs::read_to_string(path)
        .await
        .with_context(|| format!("Failed to read {}", path.display()))?;
    let value: Value = serde_json::from_str(&raw)
        .with_context(|| format!("Failed to parse JSON from {}", path.display()))?;

    if let Some(files) = value.get("files") {
        return serde_json::from_value(files.clone())
            .with_context(|| format!("Invalid workspace file list in {}", path.display()));
    }

    serde_json::from_value(value)
        .with_context(|| format!("Invalid workspace file array in {}", path.display()))
}

async fn load_workspace_update_request(
    files_path: &Path,
    delete_path: Option<&Path>,
    commit_message: Option<String>,
) -> Result<UpdateWorkspaceFilesRequest> {
    let raw = tokio::fs::read_to_string(files_path)
        .await
        .with_context(|| format!("Failed to read {}", files_path.display()))?;
    let value: Value = serde_json::from_str(&raw)
        .with_context(|| format!("Failed to parse JSON from {}", files_path.display()))?;

    let mut payload = if value.get("files").is_some() {
        serde_json::from_value::<UpdateWorkspaceFilesRequest>(value).with_context(|| {
            format!(
                "Invalid workspace update payload in {}",
                files_path.display()
            )
        })?
    } else {
        UpdateWorkspaceFilesRequest {
            files: load_workspace_files(files_path).await?,
            delete_files: None,
            commit_message: None,
        }
    };

    if let Some(delete_path) = delete_path {
        payload.delete_files = Some(load_delete_files(delete_path).await?);
    }
    if let Some(commit_message) = commit_message {
        payload.commit_message = Some(commit_message);
    }

    Ok(payload)
}

async fn load_delete_files(path: &Path) -> Result<Vec<String>> {
    let raw = tokio::fs::read_to_string(path)
        .await
        .with_context(|| format!("Failed to read {}", path.display()))?;
    let value: Value = serde_json::from_str(&raw)
        .with_context(|| format!("Failed to parse JSON from {}", path.display()))?;

    if let Some(delete_files) = value.get("delete_files") {
        return serde_json::from_value(delete_files.clone())
            .with_context(|| format!("Invalid delete file list in {}", path.display()));
    }

    serde_json::from_value(value)
        .with_context(|| format!("Invalid delete file array in {}", path.display()))
}

fn resolve_attendee_id(
    attendee_id: Option<String>,
    session: Option<&StoredSession>,
    command_name: &str,
) -> Result<String> {
    if let Some(attendee_id) = attendee_id {
        return Ok(attendee_id);
    }
    if let Some(session) = session {
        if session.role.as_deref() == Some("attendee") {
            if let Some(subject) = session.sub.as_deref() {
                return Ok(subject.to_string());
            }
        }
    }
    bail!(
        "Missing attendee id for `{command_name}`. Pass --attendee-id or use an attendee session."
    );
}

fn resolve_active_profile(
    global: &GlobalOptions,
    config: &CliConfig,
) -> Result<Option<(String, ConnectionProfile)>> {
    let profile_name = global
        .profile
        .as_deref()
        .or(config.current_profile.as_deref());

    match profile_name {
        Some(profile_name) => {
            let profile = config
                .profiles
                .get(profile_name)
                .cloned()
                .ok_or_else(|| anyhow!("Unknown profile: {profile_name}"))?;
            Ok(Some((profile_name.to_string(), profile)))
        }
        None => Ok(None),
    }
}

fn resolve_session_file(
    global: &GlobalOptions,
    active_profile: Option<&(String, ConnectionProfile)>,
) -> PathBuf {
    if let Some(path) = &global.session_file {
        return path.clone();
    }
    if let Some((profile_name, _)) = active_profile {
        return default_profile_session_path(profile_name);
    }
    default_session_path()
}

fn resolve_base_url(
    explicit: Option<&str>,
    profile: Option<&ConnectionProfile>,
    session: Option<&StoredSession>,
) -> String {
    if let Some(explicit) = explicit {
        return explicit.trim_end_matches('/').to_string();
    }
    if let Some(profile) = profile {
        return profile.base_url.trim_end_matches('/').to_string();
    }
    if let Some(session) = session {
        return session.base_url.trim_end_matches('/').to_string();
    }
    env::var("OPEN_CODELABS_BASE_URL")
        .unwrap_or_else(|_| "http://localhost:8080".to_string())
        .trim_end_matches('/')
        .to_string()
}

fn static_runtime_info(runtime: RuntimePreference) -> Option<CliRuntimeInfo> {
    match runtime {
        RuntimePreference::Auto => None,
        RuntimePreference::Backend => Some(CliRuntimeInfo {
            runtime: "backend".to_string(),
            version: "unknown".to_string(),
            auth_methods: vec!["browser".to_string(), "password".to_string()],
            capabilities: CliRuntimeCapabilities {
                admin_api: true,
                backup: true,
                workspace: true,
                audit: true,
                browser_auth: true,
            },
        }),
        RuntimePreference::Firebase => Some(CliRuntimeInfo {
            runtime: "firebase".to_string(),
            version: "frontend-managed".to_string(),
            auth_methods: vec!["google".to_string()],
            capabilities: empty_capabilities(),
        }),
        RuntimePreference::Supabase => Some(CliRuntimeInfo {
            runtime: "supabase".to_string(),
            version: "frontend-managed".to_string(),
            auth_methods: vec!["google".to_string()],
            capabilities: empty_capabilities(),
        }),
    }
}

fn empty_capabilities() -> CliRuntimeCapabilities {
    CliRuntimeCapabilities {
        admin_api: false,
        backup: false,
        workspace: false,
        audit: false,
        browser_auth: false,
    }
}

fn print_session(snapshot: &SessionSnapshot) {
    println!("subject: {}", snapshot.sub);
    println!("role: {}", snapshot.role);
    if let Some(codelab_id) = snapshot.codelab_id.as_deref() {
        println!("codelab_id: {codelab_id}");
    }
    println!("expires_at: {}", snapshot.exp);
}

fn print_codelab_list(codelabs: &[Codelab]) {
    println!("{:<38} {:<7} {:<20} {}", "id", "public", "author", "title");
    println!("{}", "-".repeat(96));
    for codelab in codelabs {
        println!(
            "{:<38} {:<7} {:<20} {}",
            codelab.id,
            if codelab.is_public != 0 { "yes" } else { "no" },
            truncate(&codelab.author, 20),
            codelab.title
        );
    }
}

fn print_codelab_detail(codelab: &Codelab, steps: &[Step]) {
    println!("id: {}", codelab.id);
    println!("title: {}", codelab.title);
    println!("author: {}", codelab.author);
    println!(
        "public: {}",
        if codelab.is_public != 0 { "yes" } else { "no" }
    );
    println!("steps: {}", steps.len());
    for step in steps {
        println!("  {:>2}. {}", step.step_number, step.title);
    }
}

fn print_backup_summary(summary: &BackupSummary) {
    println!("version: {}", summary.version);
    println!("created_at: {}", summary.created_at);
    println!("codelabs: {}", summary.codelabs);
    println!("steps: {}", summary.steps);
    println!("attendees: {}", summary.attendees);
    println!("materials: {}", summary.materials);
    println!("quizzes: {}", summary.quizzes);
    println!("submissions: {}", summary.submissions);
    println!("audit_logs: {}", summary.audit_logs);
    println!("uploads_files: {}", summary.uploads_files);
    println!("workspaces_files: {}", summary.workspaces_files);
}

fn print_workspace_info(info: &CodeServerInfo) {
    println!("path: {}", info.path);
    println!("structure_type: {}", info.structure_type);
}

fn print_updates_summary(summary: &UpdateCheckSummary) {
    println!(
        "{:<10} {:<12} {:<12} {:<8} {}",
        "component", "current", "latest", "update", "error"
    );
    println!("{}", "-".repeat(88));
    for (name, status) in [
        ("frontend", &summary.frontend),
        ("backend", &summary.backend),
    ] {
        println!(
            "{:<10} {:<12} {:<12} {:<8} {}",
            name,
            status.current.as_deref().unwrap_or("-"),
            status.latest.as_deref().unwrap_or("-"),
            if status.update_available { "yes" } else { "no" },
            status.error.as_deref().unwrap_or("-")
        );
    }
}

fn print_connect_profiles(config: &CliConfig) {
    if config.profiles.is_empty() {
        println!("No saved profiles.");
        return;
    }

    println!(
        "{:<9} {:<20} {:<10} {}",
        "current", "name", "runtime", "base_url"
    );
    println!("{}", "-".repeat(96));
    for (name, profile) in &config.profiles {
        let marker = if config.current_profile.as_deref() == Some(name.as_str()) {
            "*"
        } else {
            ""
        };
        println!(
            "{:<9} {:<20} {:<10} {}",
            marker,
            name,
            profile.runtime.as_str(),
            profile.base_url
        );
    }
}

fn print_connect_status(status: &ConnectStatusOutput) {
    println!(
        "profile: {}",
        status.profile.as_deref().unwrap_or("(implicit default)")
    );
    println!("base_url: {}", status.base_url);
    println!("session_file: {}", status.session_file.display());
    println!("runtime_preference: {}", status.runtime_preference);
    println!("runtime: {}", status.runtime);
    if let Some(version) = &status.version {
        println!("version: {version}");
    }
    println!("reachable: {}", if status.reachable { "yes" } else { "no" });
    if !status.auth_methods.is_empty() {
        println!("auth_methods: {}", status.auth_methods.join(", "));
    }
    println!(
        "capabilities: admin_api={}, backup={}, workspace={}, audit={}, browser_auth={}",
        status.capabilities.admin_api,
        status.capabilities.backup,
        status.capabilities.workspace,
        status.capabilities.audit,
        status.capabilities.browser_auth
    );
    if let Some(error) = &status.probe_error {
        println!("probe_error: {error}");
    }
}

fn print_auth_status(status: &AuthStatusOutput) {
    println!(
        "profile: {}",
        status.profile.as_deref().unwrap_or("(implicit default)")
    );
    println!("base_url: {}", status.base_url);
    println!("session_file: {}", status.session_file.display());
    println!(
        "authenticated: {}",
        if status.authenticated { "yes" } else { "no" }
    );
    if let Some(subject) = &status.subject {
        println!("subject: {subject}");
    }
    if let Some(role) = &status.role {
        println!("role: {role}");
    }
    if let Some(codelab_id) = &status.codelab_id {
        println!("codelab_id: {codelab_id}");
    }
    if let Some(expires_at) = status.expires_at {
        println!("expires_at: {expires_at}");
    }
    if let Some(error) = &status.error {
        println!("error: {error}");
    }
}

fn print_audit_logs(logs: &[AuditLog]) {
    println!(
        "{:<20} {:<24} {:<10} {:<38}",
        "created_at", "action", "actor", "codelab_id"
    );
    println!("{}", "-".repeat(108));
    for log in logs {
        println!(
            "{:<20} {:<24} {:<10} {:<38}",
            truncate(&log.created_at, 20),
            truncate(&log.action, 24),
            truncate(&log.actor_type, 10),
            log.codelab_id.as_deref().unwrap_or("-")
        );
    }
}

fn print_json<T: Serialize>(value: &T) -> Result<()> {
    println!(
        "{}",
        serde_json::to_string_pretty(value).context("Failed to serialize JSON output")?
    );
    Ok(())
}

fn truncate(value: &str, max_len: usize) -> String {
    if value.chars().count() <= max_len {
        return value.to_string();
    }
    let mut truncated = value.chars().take(max_len).collect::<String>();
    truncated.push_str("...");
    truncated
}

fn parse_cli() -> Result<(GlobalOptions, Command)> {
    let mut global = GlobalOptions::default();
    let filtered_args = extract_global_options(env::args().skip(1).collect(), &mut global)?;
    let mut args = Args::new(filtered_args);

    let Some(command) = args.next() else {
        return Ok((global, Command::Help));
    };

    let command = match command.as_str() {
        "init" => Command::Init(parse_init(&mut args)?),
        "admin" => Command::Admin(parse_admin(&mut args)?),
        "auth" => Command::Auth(parse_auth(&mut args)?),
        "connect" => Command::Connect(parse_connect(&mut args)?),
        "public" => Command::Public(parse_public(&mut args)?),
        "mcp" => Command::Mcp(parse_mcp(&mut args)?),
        "bench" => Command::Bench(parse_bench(&mut args)?),
        "run" => Command::Run(parse_run(&mut args)?),
        "ps" => Command::Ps(parse_ps(&mut args)?),
        "logs" => Command::Logs(parse_logs(&mut args)?),
        "restart" => Command::Restart(parse_restart(&mut args)?),
        "down" => Command::Down(parse_down(&mut args)?),
        "login" => Command::Login(parse_login(&mut args)?),
        "logout" => Command::Logout,
        "session" => Command::Session,
        "codelab" => Command::Codelab(parse_codelab(&mut args)?),
        "backup" => Command::Backup(parse_backup(&mut args)?),
        "audit" => Command::Audit(parse_audit(&mut args)?),
        "workspace" => Command::Workspace(parse_workspace(&mut args)?),
        "attendee" => Command::Attendee(parse_attendee(&mut args)?),
        "help" => {
            if args.peek().is_some() {
                Command::HelpDesk(parse_helpdesk(&mut args)?)
            } else {
                Command::Help
            }
        }
        "feedback" => Command::Feedback(parse_feedback(&mut args)?),
        "materials" | "material" => Command::Materials(parse_material(&mut args)?),
        "quiz" | "quizzes" => Command::Quiz(parse_quiz(&mut args)?),
        "submission" | "submissions" => Command::Submission(parse_submission(&mut args)?),
        "chat" => Command::Chat(parse_chat(&mut args)?),
        "upload" => Command::Upload(parse_upload(&mut args)?),
        "inline" => Command::Inline(parse_inline(&mut args)?),
        "ai" => Command::Ai(parse_ai(&mut args)?),
        other => bail!("Unknown command: {other}"),
    };

    args.ensure_exhausted()?;
    Ok((global, command))
}

fn parse_init(args: &mut Args) -> Result<InitCommand> {
    if let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Err(help_error("init")),
            other => bail!("Unknown init option: {other}"),
        }
    }

    Ok(InitCommand)
}

fn parse_admin(args: &mut Args) -> Result<AdminCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("admin"));
    };

    match subcommand.as_str() {
        "settings" => {
            let mut gemini_api_key = None;
            let mut admin_password = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--gemini-api-key" => {
                        gemini_api_key = Some(args.next_required("--gemini-api-key")?)
                    }
                    "--admin-password" => {
                        admin_password = Some(args.next_required("--admin-password")?)
                    }
                    "-h" | "--help" => return Err(help_error("admin settings")),
                    other => bail!("Unknown admin settings option: {other}"),
                }
            }

            Ok(AdminCommand::Settings {
                gemini_api_key: gemini_api_key.unwrap_or_default(),
                admin_password,
            })
        }
        "updates" => Ok(AdminCommand::Updates),
        _ => Err(help_error("admin")),
    }
}

fn parse_auth(args: &mut Args) -> Result<AuthCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("auth"));
    };

    match subcommand.as_str() {
        "login" => {
            let mut command = AuthLoginCommand::default();
            let mut interactive = false;
            let mut saw_option = false;
            while let Some(arg) = args.next() {
                saw_option = true;
                match arg.as_str() {
                    "--no-open" => command.no_open = true,
                    "--interactive" => interactive = true,
                    "-h" | "--help" => return Err(help_error("auth login")),
                    other => bail!("Unknown auth login option: {other}"),
                }
            }
            if interactive || (!saw_option && interactive_terminal_available()) {
                command = prompt_auth_login_command(command)?;
            }
            Ok(AuthCommand::Login(command))
        }
        "logout" => Ok(AuthCommand::Logout),
        "status" => Ok(AuthCommand::Status),
        _ => Err(help_error("auth")),
    }
}

fn extract_global_options(items: Vec<String>, global: &mut GlobalOptions) -> Result<Vec<String>> {
    let mut filtered = Vec::new();
    let mut index = 0;

    while index < items.len() {
        match items[index].as_str() {
            "--base-url" => {
                index += 1;
                let value = items
                    .get(index)
                    .cloned()
                    .ok_or_else(|| anyhow!("Missing value for --base-url"))?;
                global.base_url = Some(value);
            }
            "--session-file" => {
                index += 1;
                let value = items
                    .get(index)
                    .cloned()
                    .ok_or_else(|| anyhow!("Missing value for --session-file"))?;
                global.session_file = Some(PathBuf::from(value));
            }
            "--config-file" => {
                index += 1;
                let value = items
                    .get(index)
                    .cloned()
                    .ok_or_else(|| anyhow!("Missing value for --config-file"))?;
                global.config_file = PathBuf::from(value);
            }
            "--profile" => {
                index += 1;
                let value = items
                    .get(index)
                    .cloned()
                    .ok_or_else(|| anyhow!("Missing value for --profile"))?;
                global.profile = Some(value);
            }
            "--json" => {
                global.json = true;
            }
            "-h" | "--help" if filtered.is_empty() => {
                return Ok(Vec::new());
            }
            _ => filtered.push(items[index].clone()),
        }
        index += 1;
    }

    Ok(filtered)
}

fn parse_connect(args: &mut Args) -> Result<ConnectCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("connect"));
    };

    match subcommand.as_str() {
        "add" => {
            let mut name = None;
            let mut url = None;
            let mut runtime = RuntimePreference::Auto;
            let mut activate = false;
            let mut interactive = false;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--name" => name = Some(args.next_required("--name")?),
                    "--url" => url = Some(args.next_required("--url")?),
                    "--runtime" => {
                        let value = args.next_required("--runtime")?;
                        runtime = RuntimePreference::parse(&value)
                            .ok_or_else(|| anyhow!("Invalid runtime: {value}"))?;
                    }
                    "--activate" => activate = true,
                    "--interactive" => interactive = true,
                    "-h" | "--help" => return Err(help_error("connect add")),
                    other => bail!("Unknown connect add option: {other}"),
                }
            }

            if interactive
                || ((name.is_none() || url.is_none()) && interactive_terminal_available())
            {
                let prompted = prompt_connect_add(name, url, runtime, activate)?;
                return Ok(ConnectCommand::Add {
                    name: prompted.0,
                    url: prompted.1,
                    runtime: prompted.2,
                    activate: prompted.3,
                });
            }

            Ok(ConnectCommand::Add {
                name: name.ok_or_else(|| anyhow!("Missing --name"))?,
                url: url.ok_or_else(|| anyhow!("Missing --url"))?,
                runtime,
                activate,
            })
        }
        "use" => {
            let mut name = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--name" => name = Some(args.next_required("--name")?),
                    "-h" | "--help" => return Err(help_error("connect use")),
                    other => bail!("Unknown connect use option: {other}"),
                }
            }
            Ok(ConnectCommand::Use { name })
        }
        "list" => Ok(ConnectCommand::List),
        "status" => Ok(ConnectCommand::Status),
        _ => Err(help_error("connect")),
    }
}

fn parse_public(args: &mut Args) -> Result<PublicCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("public"));
    };

    match subcommand.as_str() {
        "up" => {
            let mut tunnel = PublicTunnelKind::Ngrok;
            let mut port = None;
            let mut log_file = None;
            let mut no_open = false;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--tunnel" => {
                        let value = args.next_required("--tunnel")?;
                        tunnel = PublicTunnelKind::parse(&value)
                            .ok_or_else(|| anyhow!("Invalid value for --tunnel: {value}"))?;
                    }
                    "--ngrok" => tunnel = PublicTunnelKind::Ngrok,
                    "--bore" => tunnel = PublicTunnelKind::Bore,
                    "--cloudflare" => tunnel = PublicTunnelKind::Cloudflare,
                    "--port" => {
                        let value = args.next_required("--port")?;
                        port = Some(
                            value
                                .parse::<u16>()
                                .with_context(|| format!("Invalid value for --port: {value}"))?,
                        );
                    }
                    "--log-file" => {
                        log_file = Some(PathBuf::from(args.next_required("--log-file")?))
                    }
                    "--no-open" => no_open = true,
                    "-h" | "--help" => return Err(help_error("public up")),
                    other => bail!("Unknown public up option: {other}"),
                }
            }

            Ok(PublicCommand::Up(PublicUpCommand {
                tunnel,
                port,
                log_file,
                no_open,
            }))
        }
        "status" => Ok(PublicCommand::Status),
        "down" => Ok(PublicCommand::Down),
        _ => Err(help_error("public")),
    }
}

fn parse_mcp(args: &mut Args) -> Result<McpCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("mcp"));
    };

    match subcommand.as_str() {
        "serve" => {
            if let Some(arg) = args.next() {
                match arg.as_str() {
                    "-h" | "--help" => return Err(help_error("mcp serve")),
                    other => bail!("Unknown mcp serve option: {other}"),
                }
            }
            Ok(McpCommand::Serve)
        }
        _ => Err(help_error("mcp")),
    }
}

fn parse_bench(args: &mut Args) -> Result<BenchCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("bench"));
    };
    let target = BenchTarget::parse(&subcommand).ok_or_else(|| help_error("bench"))?;
    Ok(BenchCommand {
        target,
        args: args.remaining(),
    })
}

fn parse_run(args: &mut Args) -> Result<RunCommand> {
    let mut command = default_run_command();
    let mut interactive = false;
    let mut saw_option = false;

    while let Some(arg) = args.next() {
        saw_option = true;
        match arg.as_str() {
            "--engine" => {
                let value = args.next_required("--engine")?;
                command.engine = RunEnginePreference::parse(&value)
                    .ok_or_else(|| anyhow!("Invalid value for --engine: {value}"))?;
            }
            "--postgres" => command.postgres = true,
            "--pull" => command.pull = true,
            "--open" => command.open = true,
            "--interactive" => interactive = true,
            "--admin-id" => command.admin_id = args.next_required("--admin-id")?,
            "--admin-pw" => command.admin_pw = args.next_required("--admin-pw")?,
            "--data-dir" => {
                command.data_dir = Some(PathBuf::from(args.next_required("--data-dir")?))
            }
            "--frontend-port" => {
                let value = args.next_required("--frontend-port")?;
                command.frontend_port = value
                    .parse::<u16>()
                    .with_context(|| format!("Invalid value for --frontend-port: {value}"))?;
            }
            "--backend-port" => {
                let value = args.next_required("--backend-port")?;
                command.backend_port = value
                    .parse::<u16>()
                    .with_context(|| format!("Invalid value for --backend-port: {value}"))?;
            }
            "--image-registry" => {
                command.image_registry = args.next_required("--image-registry")?
            }
            "--image-namespace" => {
                command.image_namespace = args.next_required("--image-namespace")?
            }
            "--image-tag" => command.image_tag = args.next_required("--image-tag")?,
            "-h" | "--help" => return Err(help_error("run")),
            other => bail!("Unknown run option: {other}"),
        }
    }

    if interactive || (!saw_option && interactive_terminal_available()) {
        command = prompt_run_command(command, !saw_option)?;
    }

    Ok(command)
}

fn parse_ps(args: &mut Args) -> Result<PsCommand> {
    let mut service = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--service" => service = Some(args.next_required("--service")?),
            "-h" | "--help" => return Err(help_error("ps")),
            other => bail!("Unknown ps option: {other}"),
        }
    }
    Ok(PsCommand { service })
}

fn parse_logs(args: &mut Args) -> Result<LogsCommand> {
    let mut service = None;
    let mut tail = None;
    let mut follow = true;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--service" => service = Some(args.next_required("--service")?),
            "--tail" => {
                let value = args.next_required("--tail")?;
                tail = Some(
                    value
                        .parse::<usize>()
                        .with_context(|| format!("Invalid value for --tail: {value}"))?,
                );
            }
            "--no-follow" => follow = false,
            "-h" | "--help" => return Err(help_error("logs")),
            other => bail!("Unknown logs option: {other}"),
        }
    }

    Ok(LogsCommand {
        service,
        tail,
        follow,
    })
}

fn parse_restart(args: &mut Args) -> Result<RestartCommand> {
    let mut service = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--service" => service = Some(args.next_required("--service")?),
            "-h" | "--help" => return Err(help_error("restart")),
            other => bail!("Unknown restart option: {other}"),
        }
    }
    Ok(RestartCommand { service })
}

fn parse_down(args: &mut Args) -> Result<DownCommand> {
    let mut volumes = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--volumes" => volumes = true,
            "-h" | "--help" => return Err(help_error("down")),
            other => bail!("Unknown down option: {other}"),
        }
    }
    Ok(DownCommand { volumes })
}

fn parse_login(args: &mut Args) -> Result<LoginCommand> {
    let mut admin_id = env::var("OPEN_CODELABS_ADMIN_ID").ok();
    let mut admin_pw = env::var("OPEN_CODELABS_ADMIN_PW").ok();
    let mut interactive = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--admin-id" => admin_id = Some(args.next_required("--admin-id")?),
            "--admin-pw" => admin_pw = Some(args.next_required("--admin-pw")?),
            "--interactive" => interactive = true,
            "-h" | "--help" => return Err(help_error("login")),
            other => bail!("Unknown login option: {other}"),
        }
    }

    if interactive
        || ((admin_id.is_none() || admin_pw.is_none()) && interactive_terminal_available())
    {
        ensure_interactive_terminal("`oc login`")?;

        println!("Open Codelabs direct admin login");
        println!("Use arrows to move and Enter to continue.\n");

        admin_id = Some(prompt_line(
            "Admin username",
            Some(admin_id.as_deref().unwrap_or("admin")),
        )?);

        admin_pw = if admin_pw.is_some() {
            let password_choice = prompt_select(
                "How should the password be provided?",
                &[
                    "Keep the current password from the environment",
                    "Type a password now",
                ],
                0,
            )?;
            if password_choice == 0 {
                admin_pw
            } else {
                Some(prompt_password("Admin password")?)
            }
        } else {
            Some(prompt_password("Admin password")?)
        };
    }

    Ok(LoginCommand {
        admin_id: admin_id.ok_or_else(|| anyhow!("Missing --admin-id"))?,
        admin_pw: admin_pw.ok_or_else(|| anyhow!("Missing --admin-pw"))?,
    })
}

fn parse_codelab(args: &mut Args) -> Result<CodelabCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("codelab"));
    };

    match subcommand.as_str() {
        "list" => Ok(CodelabCommand::List),
        "reference" => Ok(CodelabCommand::Reference),
        "get" => Ok(CodelabCommand::Get {
            id: parse_required_string_flag(args, "--id", "codelab get")?,
        }),
        "create" => parse_create_codelab(args),
        "update" => parse_update_codelab(args),
        "delete" => Ok(CodelabCommand::Delete {
            id: parse_required_string_flag(args, "--id", "codelab delete")?,
        }),
        "copy" => Ok(CodelabCommand::Copy {
            id: parse_required_string_flag(args, "--id", "codelab copy")?,
        }),
        "export" => parse_codelab_export(args),
        "import" => Ok(CodelabCommand::Import {
            file: PathBuf::from(parse_required_string_flag(
                args,
                "--file",
                "codelab import",
            )?),
        }),
        "pull" => parse_codelab_pull(args),
        "validate" => Ok(CodelabCommand::Validate {
            manifest: PathBuf::from(parse_required_string_flag(
                args,
                "--manifest",
                "codelab validate",
            )?),
        }),
        "push" => parse_codelab_push(args),
        "status" => Ok(CodelabCommand::Status {
            id: parse_required_string_flag(args, "--id", "codelab status")?,
        }),
        "push-steps" => parse_push_steps(args),
        _ => Err(help_error("codelab")),
    }
}

fn parse_create_codelab(args: &mut Args) -> Result<CodelabCommand> {
    let mut title = None;
    let mut description = None;
    let mut author = None;
    let mut guide_file = None;
    let mut is_public = true;
    let mut quiz_enabled = false;
    let mut require_quiz = false;
    let mut require_feedback = false;
    let mut require_submission = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--title" => title = Some(args.next_required("--title")?),
            "--description" => description = Some(args.next_required("--description")?),
            "--author" => author = Some(args.next_required("--author")?),
            "--guide-file" => guide_file = Some(PathBuf::from(args.next_required("--guide-file")?)),
            "--private" => is_public = false,
            "--quiz-enabled" => quiz_enabled = true,
            "--require-quiz" => require_quiz = true,
            "--require-feedback" => require_feedback = true,
            "--require-submission" => require_submission = true,
            "-h" | "--help" => return Err(help_error("codelab create")),
            other => bail!("Unknown codelab create option: {other}"),
        }
    }

    Ok(CodelabCommand::Create(CreateCodelabCommand {
        title: title.ok_or_else(|| anyhow!("Missing --title"))?,
        description: description.ok_or_else(|| anyhow!("Missing --description"))?,
        author: author.ok_or_else(|| anyhow!("Missing --author"))?,
        is_public,
        quiz_enabled,
        require_quiz,
        require_feedback,
        require_submission,
        guide_file,
    }))
}

fn parse_update_codelab(args: &mut Args) -> Result<CodelabCommand> {
    let mut id = None;
    let mut title = None;
    let mut description = None;
    let mut author = None;
    let mut guide_file = None;
    let mut is_public = true;
    let mut quiz_enabled = false;
    let mut require_quiz = false;
    let mut require_feedback = false;
    let mut require_submission = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--id" => id = Some(args.next_required("--id")?),
            "--title" => title = Some(args.next_required("--title")?),
            "--description" => description = Some(args.next_required("--description")?),
            "--author" => author = Some(args.next_required("--author")?),
            "--guide-file" => guide_file = Some(PathBuf::from(args.next_required("--guide-file")?)),
            "--private" => is_public = false,
            "--quiz-enabled" => quiz_enabled = true,
            "--require-quiz" => require_quiz = true,
            "--require-feedback" => require_feedback = true,
            "--require-submission" => require_submission = true,
            "-h" | "--help" => return Err(help_error("codelab update")),
            other => bail!("Unknown codelab update option: {other}"),
        }
    }

    Ok(CodelabCommand::Update {
        id: id.ok_or_else(|| anyhow!("Missing --id"))?,
        command: CreateCodelabCommand {
            title: title.ok_or_else(|| anyhow!("Missing --title"))?,
            description: description.ok_or_else(|| anyhow!("Missing --description"))?,
            author: author.ok_or_else(|| anyhow!("Missing --author"))?,
            is_public,
            quiz_enabled,
            require_quiz,
            require_feedback,
            require_submission,
            guide_file,
        },
    })
}

fn parse_codelab_export(args: &mut Args) -> Result<CodelabCommand> {
    let mut id = None;
    let mut output = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--id" => id = Some(args.next_required("--id")?),
            "--output" => output = Some(PathBuf::from(args.next_required("--output")?)),
            "-h" | "--help" => return Err(help_error("codelab export")),
            other => bail!("Unknown codelab export option: {other}"),
        }
    }

    Ok(CodelabCommand::Export {
        id: id.ok_or_else(|| anyhow!("Missing --id"))?,
        output,
    })
}

fn parse_push_steps(args: &mut Args) -> Result<CodelabCommand> {
    let mut id = None;
    let mut file = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--id" => id = Some(args.next_required("--id")?),
            "--file" => file = Some(PathBuf::from(args.next_required("--file")?)),
            "-h" | "--help" => return Err(help_error("codelab push-steps")),
            other => bail!("Unknown codelab push-steps option: {other}"),
        }
    }

    Ok(CodelabCommand::PushSteps {
        id: id.ok_or_else(|| anyhow!("Missing --id"))?,
        file: file.ok_or_else(|| anyhow!("Missing --file"))?,
    })
}

fn parse_codelab_pull(args: &mut Args) -> Result<CodelabCommand> {
    let mut id = None;
    let mut output = None;
    let mut format = ManifestFormat::Yaml;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--id" => id = Some(args.next_required("--id")?),
            "--output" => output = Some(PathBuf::from(args.next_required("--output")?)),
            "--format" => {
                let value = args.next_required("--format")?;
                format = ManifestFormat::parse(&value)
                    .ok_or_else(|| anyhow!("Invalid manifest format: {value}"))?;
            }
            "-h" | "--help" => return Err(help_error("codelab pull")),
            other => bail!("Unknown codelab pull option: {other}"),
        }
    }

    Ok(CodelabCommand::Pull {
        id: id.ok_or_else(|| anyhow!("Missing --id"))?,
        output,
        format,
    })
}

fn parse_codelab_push(args: &mut Args) -> Result<CodelabCommand> {
    let mut manifest = None;
    let mut id = None;
    let mut upsert_by_title = false;
    let mut write_id = false;
    let mut dry_run = false;
    let mut skip_workspace = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--manifest" => manifest = Some(PathBuf::from(args.next_required("--manifest")?)),
            "--id" => id = Some(args.next_required("--id")?),
            "--upsert-by-title" => upsert_by_title = true,
            "--write-id" => write_id = true,
            "--dry-run" => dry_run = true,
            "--skip-workspace" => skip_workspace = true,
            "-h" | "--help" => return Err(help_error("codelab push")),
            other => bail!("Unknown codelab push option: {other}"),
        }
    }

    Ok(CodelabCommand::Push {
        manifest: manifest.ok_or_else(|| anyhow!("Missing --manifest"))?,
        id,
        upsert_by_title,
        write_id,
        dry_run,
        skip_workspace,
    })
}

fn parse_backup(args: &mut Args) -> Result<BackupCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("backup"));
    };

    match subcommand.as_str() {
        "export" => {
            let mut output = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--output" => output = Some(PathBuf::from(args.next_required("--output")?)),
                    "-h" | "--help" => return Err(help_error("backup export")),
                    other => bail!("Unknown backup export option: {other}"),
                }
            }
            Ok(BackupCommand::Export { output })
        }
        "inspect" => Ok(BackupCommand::Inspect {
            file: PathBuf::from(parse_required_string_flag(
                args,
                "--file",
                "backup inspect",
            )?),
        }),
        "restore" => Ok(BackupCommand::Restore {
            file: PathBuf::from(parse_required_string_flag(
                args,
                "--file",
                "backup restore",
            )?),
        }),
        _ => Err(help_error("backup")),
    }
}

fn parse_audit(args: &mut Args) -> Result<AuditCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("audit"));
    };
    match subcommand.as_str() {
        "logs" => {
            let mut limit = None;
            let mut offset = None;
            let mut action = None;
            let mut codelab_id = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--limit" => {
                        let value = args.next_required("--limit")?;
                        limit = Some(
                            value
                                .parse::<usize>()
                                .with_context(|| format!("Invalid value for --limit: {value}"))?,
                        );
                    }
                    "--offset" => {
                        let value = args.next_required("--offset")?;
                        offset = Some(
                            value
                                .parse::<usize>()
                                .with_context(|| format!("Invalid value for --offset: {value}"))?,
                        );
                    }
                    "--action" => action = Some(args.next_required("--action")?),
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "-h" | "--help" => return Err(help_error("audit logs")),
                    other => bail!("Unknown audit logs option: {other}"),
                }
            }

            Ok(AuditCommand::Logs {
                limit,
                offset,
                action,
                codelab_id,
            })
        }
        _ => Err(help_error("audit")),
    }
}

fn parse_workspace(args: &mut Args) -> Result<WorkspaceCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("workspace"));
    };

    match subcommand.as_str() {
        "create" => {
            let mut codelab_id = None;
            let mut structure_type = None;
            let mut files_json = None;
            let mut dir = None;
            let mut exclude = Vec::new();

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--structure-type" => {
                        structure_type = Some(args.next_required("--structure-type")?)
                    }
                    "--files-json" => {
                        files_json = Some(PathBuf::from(args.next_required("--files-json")?))
                    }
                    "--dir" => dir = Some(PathBuf::from(args.next_required("--dir")?)),
                    "--exclude" => exclude.push(args.next_required("--exclude")?),
                    "-h" | "--help" => return Err(help_error("workspace create")),
                    other => bail!("Unknown workspace create option: {other}"),
                }
            }

            if files_json.is_some() && dir.is_some() {
                bail!("Specify either --files-json or --dir, not both.");
            }

            Ok(WorkspaceCommand::Create {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                structure_type,
                files_json,
                dir,
                exclude,
            })
        }
        "info" => Ok(WorkspaceCommand::Info {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "workspace info")?,
        }),
        "download" => {
            let mut codelab_id = None;
            let mut output = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--output" => output = Some(PathBuf::from(args.next_required("--output")?)),
                    "-h" | "--help" => return Err(help_error("workspace download")),
                    other => bail!("Unknown workspace download option: {other}"),
                }
            }

            Ok(WorkspaceCommand::Download {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                output,
            })
        }
        "delete" => Ok(WorkspaceCommand::Delete {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "workspace delete")?,
        }),
        "branches" => Ok(WorkspaceCommand::Branches {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "workspace branches")?,
        }),
        "branch-create" => {
            let mut codelab_id = None;
            let mut step_number = None;
            let mut branch_type = "start".to_string();

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--step-number" => {
                        let value = args.next_required("--step-number")?;
                        step_number = Some(value.parse::<i32>().with_context(|| {
                            format!("Invalid value for --step-number: {value}")
                        })?);
                    }
                    "--branch-type" => branch_type = args.next_required("--branch-type")?,
                    "-h" | "--help" => return Err(help_error("workspace branch-create")),
                    other => bail!("Unknown workspace branch-create option: {other}"),
                }
            }

            Ok(WorkspaceCommand::BranchCreate {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                step_number: step_number.ok_or_else(|| anyhow!("Missing --step-number"))?,
                branch_type,
            })
        }
        "branch-files" => {
            let mut codelab_id = None;
            let mut branch = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--branch" => branch = Some(args.next_required("--branch")?),
                    "-h" | "--help" => return Err(help_error("workspace branch-files")),
                    other => bail!("Unknown workspace branch-files option: {other}"),
                }
            }

            Ok(WorkspaceCommand::BranchFiles {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                branch: branch.ok_or_else(|| anyhow!("Missing --branch"))?,
            })
        }
        "branch-read" => {
            let mut codelab_id = None;
            let mut branch = None;
            let mut file = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--branch" => branch = Some(args.next_required("--branch")?),
                    "--file" => file = Some(args.next_required("--file")?),
                    "-h" | "--help" => return Err(help_error("workspace branch-read")),
                    other => bail!("Unknown workspace branch-read option: {other}"),
                }
            }

            Ok(WorkspaceCommand::BranchRead {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                branch: branch.ok_or_else(|| anyhow!("Missing --branch"))?,
                file: file.ok_or_else(|| anyhow!("Missing --file"))?,
            })
        }
        "branch-update" => {
            let mut codelab_id = None;
            let mut branch = None;
            let mut files_json = None;
            let mut dir = None;
            let mut exclude = Vec::new();
            let mut delete_json = None;
            let mut commit_message = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--branch" => branch = Some(args.next_required("--branch")?),
                    "--files-json" => {
                        files_json = Some(PathBuf::from(args.next_required("--files-json")?))
                    }
                    "--dir" => dir = Some(PathBuf::from(args.next_required("--dir")?)),
                    "--exclude" => exclude.push(args.next_required("--exclude")?),
                    "--delete-json" => {
                        delete_json = Some(PathBuf::from(args.next_required("--delete-json")?))
                    }
                    "--commit-message" => {
                        commit_message = Some(args.next_required("--commit-message")?)
                    }
                    "-h" | "--help" => return Err(help_error("workspace branch-update")),
                    other => bail!("Unknown workspace branch-update option: {other}"),
                }
            }

            match (&files_json, &dir) {
                (Some(_), Some(_)) => bail!("Specify either --files-json or --dir, not both."),
                (None, None) => bail!("Missing --files-json or --dir"),
                _ => {}
            }

            Ok(WorkspaceCommand::BranchUpdate {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                branch: branch.ok_or_else(|| anyhow!("Missing --branch"))?,
                files_json,
                dir,
                exclude,
                delete_json,
                commit_message,
            })
        }
        "folders" => Ok(WorkspaceCommand::Folders {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "workspace folders")?,
        }),
        "folder-create" => {
            let mut codelab_id = None;
            let mut step_number = None;
            let mut folder_type = "start".to_string();
            let mut files_json = None;
            let mut dir = None;
            let mut exclude = Vec::new();

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--step-number" => {
                        let value = args.next_required("--step-number")?;
                        step_number = Some(value.parse::<i32>().with_context(|| {
                            format!("Invalid value for --step-number: {value}")
                        })?);
                    }
                    "--folder-type" => folder_type = args.next_required("--folder-type")?,
                    "--files-json" => {
                        files_json = Some(PathBuf::from(args.next_required("--files-json")?))
                    }
                    "--dir" => dir = Some(PathBuf::from(args.next_required("--dir")?)),
                    "--exclude" => exclude.push(args.next_required("--exclude")?),
                    "-h" | "--help" => return Err(help_error("workspace folder-create")),
                    other => bail!("Unknown workspace folder-create option: {other}"),
                }
            }

            match (&files_json, &dir) {
                (Some(_), Some(_)) => bail!("Specify either --files-json or --dir, not both."),
                (None, None) => bail!("Missing --files-json or --dir"),
                _ => {}
            }

            Ok(WorkspaceCommand::FolderCreate {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                step_number: step_number.ok_or_else(|| anyhow!("Missing --step-number"))?,
                folder_type,
                files_json,
                dir,
                exclude,
            })
        }
        "folder-files" => {
            let mut codelab_id = None;
            let mut folder = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--folder" => folder = Some(args.next_required("--folder")?),
                    "-h" | "--help" => return Err(help_error("workspace folder-files")),
                    other => bail!("Unknown workspace folder-files option: {other}"),
                }
            }

            Ok(WorkspaceCommand::FolderFiles {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                folder: folder.ok_or_else(|| anyhow!("Missing --folder"))?,
            })
        }
        "folder-read" => {
            let mut codelab_id = None;
            let mut folder = None;
            let mut file = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--folder" => folder = Some(args.next_required("--folder")?),
                    "--file" => file = Some(args.next_required("--file")?),
                    "-h" | "--help" => return Err(help_error("workspace folder-read")),
                    other => bail!("Unknown workspace folder-read option: {other}"),
                }
            }

            Ok(WorkspaceCommand::FolderRead {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                folder: folder.ok_or_else(|| anyhow!("Missing --folder"))?,
                file: file.ok_or_else(|| anyhow!("Missing --file"))?,
            })
        }
        "folder-update" => {
            let mut codelab_id = None;
            let mut folder = None;
            let mut files_json = None;
            let mut dir = None;
            let mut exclude = Vec::new();
            let mut delete_json = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--folder" => folder = Some(args.next_required("--folder")?),
                    "--files-json" => {
                        files_json = Some(PathBuf::from(args.next_required("--files-json")?))
                    }
                    "--dir" => dir = Some(PathBuf::from(args.next_required("--dir")?)),
                    "--exclude" => exclude.push(args.next_required("--exclude")?),
                    "--delete-json" => {
                        delete_json = Some(PathBuf::from(args.next_required("--delete-json")?))
                    }
                    "-h" | "--help" => return Err(help_error("workspace folder-update")),
                    other => bail!("Unknown workspace folder-update option: {other}"),
                }
            }

            match (&files_json, &dir) {
                (Some(_), Some(_)) => bail!("Specify either --files-json or --dir, not both."),
                (None, None) => bail!("Missing --files-json or --dir"),
                _ => {}
            }

            Ok(WorkspaceCommand::FolderUpdate {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                folder: folder.ok_or_else(|| anyhow!("Missing --folder"))?,
                files_json,
                dir,
                exclude,
                delete_json,
            })
        }
        "sync-dir" => {
            let mut codelab_id = None;
            let mut structure_type = "folder".to_string();
            let mut starter_dir = None;
            let mut final_dir = None;
            let mut step_number = 1;
            let mut final_step_number = None;
            let mut exclude = Vec::new();

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--structure-type" => {
                        structure_type = args.next_required("--structure-type")?
                    }
                    "--starter-dir" => {
                        starter_dir = Some(PathBuf::from(args.next_required("--starter-dir")?))
                    }
                    "--final-dir" => {
                        final_dir = Some(PathBuf::from(args.next_required("--final-dir")?))
                    }
                    "--step-number" => {
                        let value = args.next_required("--step-number")?;
                        step_number = value
                            .parse::<i32>()
                            .with_context(|| format!("Invalid value for --step-number: {value}"))?;
                    }
                    "--final-step-number" => {
                        let value = args.next_required("--final-step-number")?;
                        final_step_number = Some(value.parse::<i32>().with_context(|| {
                            format!("Invalid value for --final-step-number: {value}")
                        })?);
                    }
                    "--exclude" => exclude.push(args.next_required("--exclude")?),
                    "-h" | "--help" => return Err(help_error("workspace sync-dir")),
                    other => bail!("Unknown workspace sync-dir option: {other}"),
                }
            }

            if structure_type != "folder" && structure_type != "branch" {
                bail!("Invalid --structure-type `{structure_type}`. Use `folder` or `branch`.");
            }
            if step_number < 1 || final_step_number.is_some_and(|n| n < 1) {
                bail!("Step numbers must be >= 1.");
            }
            if starter_dir.is_none() && final_dir.is_none() {
                bail!("Specify at least one of --starter-dir or --final-dir.");
            }

            Ok(WorkspaceCommand::SyncDir {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                structure_type,
                starter_dir,
                final_dir,
                step_number,
                final_step_number,
                exclude,
            })
        }
        _ => Err(help_error("workspace")),
    }
}

fn parse_attendee(args: &mut Args) -> Result<AttendeeCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("attendee"));
    };

    match subcommand.as_str() {
        "join" | "register" => {
            let mut codelab_id = None;
            let mut name = None;
            let mut code = None;
            let mut email = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--name" => name = Some(args.next_required("--name")?),
                    "--code" => code = Some(args.next_required("--code")?),
                    "--email" => email = Some(args.next_required("--email")?),
                    "-h" | "--help" => return Err(help_error("attendee join")),
                    other => bail!("Unknown attendee join option: {other}"),
                }
            }

            Ok(AttendeeCommand::Join {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                name: name.ok_or_else(|| anyhow!("Missing --name"))?,
                code: code.ok_or_else(|| anyhow!("Missing --code"))?,
                email,
            })
        }
        "list" => Ok(AttendeeCommand::List {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "attendee list")?,
        }),
        "complete" => Ok(AttendeeCommand::Complete {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "attendee complete")?,
        }),
        "certificate" => {
            let mut attendee_id = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--attendee-id" => attendee_id = Some(args.next_required("--attendee-id")?),
                    "-h" | "--help" => return Err(help_error("attendee certificate")),
                    other => bail!("Unknown attendee certificate option: {other}"),
                }
            }
            Ok(AttendeeCommand::Certificate { attendee_id })
        }
        _ => Err(help_error("attendee")),
    }
}

fn parse_helpdesk(args: &mut Args) -> Result<HelpDeskCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("help"));
    };

    match subcommand.as_str() {
        "request" => {
            let mut codelab_id = None;
            let mut step_number = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--step-number" => {
                        let value = args.next_required("--step-number")?;
                        step_number = Some(value.parse::<i32>().with_context(|| {
                            format!("Invalid value for --step-number: {value}")
                        })?);
                    }
                    "-h" | "--help" => return Err(help_error("help request")),
                    other => bail!("Unknown help request option: {other}"),
                }
            }

            Ok(HelpDeskCommand::Request {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                step_number: step_number.ok_or_else(|| anyhow!("Missing --step-number"))?,
            })
        }
        "list" => Ok(HelpDeskCommand::List {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "help list")?,
        }),
        "resolve" => {
            let mut codelab_id = None;
            let mut help_id = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--help-id" => help_id = Some(args.next_required("--help-id")?),
                    "-h" | "--help" => return Err(help_error("help resolve")),
                    other => bail!("Unknown help resolve option: {other}"),
                }
            }

            Ok(HelpDeskCommand::Resolve {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                help_id: help_id.ok_or_else(|| anyhow!("Missing --help-id"))?,
            })
        }
        _ => Err(help_error("help")),
    }
}

fn parse_feedback(args: &mut Args) -> Result<FeedbackCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("feedback"));
    };

    match subcommand.as_str() {
        "submit" => {
            let mut codelab_id = None;
            let mut difficulty = None;
            let mut satisfaction = None;
            let mut comment = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--difficulty" => difficulty = Some(args.next_required("--difficulty")?),
                    "--satisfaction" => satisfaction = Some(args.next_required("--satisfaction")?),
                    "--comment" => comment = Some(args.next_required("--comment")?),
                    "-h" | "--help" => return Err(help_error("feedback submit")),
                    other => bail!("Unknown feedback submit option: {other}"),
                }
            }

            Ok(FeedbackCommand::Submit {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                difficulty: difficulty.ok_or_else(|| anyhow!("Missing --difficulty"))?,
                satisfaction: satisfaction.ok_or_else(|| anyhow!("Missing --satisfaction"))?,
                comment,
            })
        }
        "list" => Ok(FeedbackCommand::List {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "feedback list")?,
        }),
        _ => Err(help_error("feedback")),
    }
}

fn parse_material(args: &mut Args) -> Result<MaterialCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("materials"));
    };

    match subcommand.as_str() {
        "list" => Ok(MaterialCommand::List {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "materials list")?,
        }),
        "upload" => Ok(MaterialCommand::Upload {
            file: PathBuf::from(parse_required_string_flag(
                args,
                "--file",
                "materials upload",
            )?),
        }),
        "add" => {
            let mut codelab_id = None;
            let mut title = None;
            let mut material_type = None;
            let mut link_url = None;
            let mut file_path = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--title" => title = Some(args.next_required("--title")?),
                    "--type" => material_type = Some(args.next_required("--type")?),
                    "--url" => link_url = Some(args.next_required("--url")?),
                    "--file-path" => file_path = Some(args.next_required("--file-path")?),
                    "-h" | "--help" => return Err(help_error("materials add")),
                    other => bail!("Unknown materials add option: {other}"),
                }
            }

            Ok(MaterialCommand::Add {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                title: title.ok_or_else(|| anyhow!("Missing --title"))?,
                material_type: material_type.ok_or_else(|| anyhow!("Missing --type"))?,
                link_url,
                file_path,
            })
        }
        "delete" => {
            let mut codelab_id = None;
            let mut material_id = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--material-id" => material_id = Some(args.next_required("--material-id")?),
                    "-h" | "--help" => return Err(help_error("materials delete")),
                    other => bail!("Unknown materials delete option: {other}"),
                }
            }

            Ok(MaterialCommand::Delete {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                material_id: material_id.ok_or_else(|| anyhow!("Missing --material-id"))?,
            })
        }
        _ => Err(help_error("materials")),
    }
}

fn parse_quiz(args: &mut Args) -> Result<QuizCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("quiz"));
    };

    match subcommand.as_str() {
        "list" => Ok(QuizCommand::List {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "quiz list")?,
        }),
        "update" => {
            let mut codelab_id = None;
            let mut file = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--file" => file = Some(PathBuf::from(args.next_required("--file")?)),
                    "-h" | "--help" => return Err(help_error("quiz update")),
                    other => bail!("Unknown quiz update option: {other}"),
                }
            }

            Ok(QuizCommand::Update {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                file: file.ok_or_else(|| anyhow!("Missing --file"))?,
            })
        }
        "submit" => {
            let mut codelab_id = None;
            let mut file = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--file" => file = Some(PathBuf::from(args.next_required("--file")?)),
                    "-h" | "--help" => return Err(help_error("quiz submit")),
                    other => bail!("Unknown quiz submit option: {other}"),
                }
            }

            Ok(QuizCommand::Submit {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                file: file.ok_or_else(|| anyhow!("Missing --file"))?,
            })
        }
        "submissions" => Ok(QuizCommand::Submissions {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "quiz submissions")?,
        }),
        _ => Err(help_error("quiz")),
    }
}

fn parse_submission(args: &mut Args) -> Result<SubmissionCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("submission"));
    };

    match subcommand.as_str() {
        "list" => Ok(SubmissionCommand::List {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "submission list")?,
        }),
        "file" => {
            let mut codelab_id = None;
            let mut attendee_id = None;
            let mut file = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--attendee-id" => attendee_id = Some(args.next_required("--attendee-id")?),
                    "--file" => file = Some(PathBuf::from(args.next_required("--file")?)),
                    "-h" | "--help" => return Err(help_error("submission file")),
                    other => bail!("Unknown submission file option: {other}"),
                }
            }

            Ok(SubmissionCommand::File {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                attendee_id,
                file: file.ok_or_else(|| anyhow!("Missing --file"))?,
            })
        }
        "link" => {
            let mut codelab_id = None;
            let mut attendee_id = None;
            let mut url = None;
            let mut title = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--attendee-id" => attendee_id = Some(args.next_required("--attendee-id")?),
                    "--url" => url = Some(args.next_required("--url")?),
                    "--title" => title = Some(args.next_required("--title")?),
                    "-h" | "--help" => return Err(help_error("submission link")),
                    other => bail!("Unknown submission link option: {other}"),
                }
            }

            Ok(SubmissionCommand::Link {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                attendee_id,
                url: url.ok_or_else(|| anyhow!("Missing --url"))?,
                title,
            })
        }
        "delete" => {
            let mut codelab_id = None;
            let mut attendee_id = None;
            let mut submission_id = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--attendee-id" => attendee_id = Some(args.next_required("--attendee-id")?),
                    "--submission-id" => {
                        submission_id = Some(args.next_required("--submission-id")?)
                    }
                    "-h" | "--help" => return Err(help_error("submission delete")),
                    other => bail!("Unknown submission delete option: {other}"),
                }
            }

            Ok(SubmissionCommand::Delete {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                attendee_id,
                submission_id: submission_id.ok_or_else(|| anyhow!("Missing --submission-id"))?,
            })
        }
        _ => Err(help_error("submission")),
    }
}

fn parse_chat(args: &mut Args) -> Result<ChatCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("chat"));
    };

    match subcommand.as_str() {
        "history" => Ok(ChatCommand::History {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "chat history")?,
        }),
        _ => Err(help_error("chat")),
    }
}

fn parse_upload(args: &mut Args) -> Result<UploadCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("upload"));
    };

    match subcommand.as_str() {
        "image" => Ok(UploadCommand::Image {
            file: PathBuf::from(parse_required_string_flag(args, "--file", "upload image")?),
        }),
        _ => Err(help_error("upload")),
    }
}

fn parse_inline(args: &mut Args) -> Result<InlineCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("inline"));
    };

    match subcommand.as_str() {
        "list" => {
            let mut codelab_id = None;
            let mut target_type = None;
            let mut target_step_id = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--target-type" => target_type = Some(args.next_required("--target-type")?),
                    "--target-step-id" => {
                        target_step_id = Some(args.next_required("--target-step-id")?)
                    }
                    "-h" | "--help" => return Err(help_error("inline list")),
                    other => bail!("Unknown inline list option: {other}"),
                }
            }

            Ok(InlineCommand::List {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                target_type,
                target_step_id,
            })
        }
        "create" => {
            let mut codelab_id = None;
            let mut file = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--file" => file = Some(PathBuf::from(args.next_required("--file")?)),
                    "-h" | "--help" => return Err(help_error("inline create")),
                    other => bail!("Unknown inline create option: {other}"),
                }
            }

            Ok(InlineCommand::Create {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                file: file.ok_or_else(|| anyhow!("Missing --file"))?,
            })
        }
        "reply" => {
            let mut codelab_id = None;
            let mut thread_id = None;
            let mut file = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--thread-id" => thread_id = Some(args.next_required("--thread-id")?),
                    "--file" => file = Some(PathBuf::from(args.next_required("--file")?)),
                    "-h" | "--help" => return Err(help_error("inline reply")),
                    other => bail!("Unknown inline reply option: {other}"),
                }
            }

            Ok(InlineCommand::Reply {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                thread_id: thread_id.ok_or_else(|| anyhow!("Missing --thread-id"))?,
                file: file.ok_or_else(|| anyhow!("Missing --file"))?,
            })
        }
        "delete" => {
            let mut codelab_id = None;
            let mut thread_id = None;
            let mut comment_id = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "--thread-id" => thread_id = Some(args.next_required("--thread-id")?),
                    "--comment-id" => comment_id = Some(args.next_required("--comment-id")?),
                    "-h" | "--help" => return Err(help_error("inline delete")),
                    other => bail!("Unknown inline delete option: {other}"),
                }
            }

            Ok(InlineCommand::Delete {
                codelab_id: codelab_id.ok_or_else(|| anyhow!("Missing --codelab-id"))?,
                thread_id: thread_id.ok_or_else(|| anyhow!("Missing --thread-id"))?,
                comment_id: comment_id.ok_or_else(|| anyhow!("Missing --comment-id"))?,
            })
        }
        _ => Err(help_error("inline")),
    }
}

fn parse_ai(args: &mut Args) -> Result<AiCommand> {
    let Some(subcommand) = args.next() else {
        return Err(help_error("ai"));
    };

    match subcommand.as_str() {
        "conversations" => Ok(AiCommand::Conversations {
            codelab_id: parse_required_string_flag(args, "--codelab-id", "ai conversations")?,
        }),
        "stream" => Ok(AiCommand::Stream {
            file: PathBuf::from(parse_required_string_flag(args, "--file", "ai stream")?),
        }),
        "save" => Ok(AiCommand::Save {
            file: PathBuf::from(parse_required_string_flag(args, "--file", "ai save")?),
        }),
        "threads" => Ok(AiCommand::Threads),
        "thread-create" => {
            let mut title = None;
            let mut codelab_id = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--title" => title = Some(args.next_required("--title")?),
                    "--codelab-id" => codelab_id = Some(args.next_required("--codelab-id")?),
                    "-h" | "--help" => return Err(help_error("ai thread-create")),
                    other => bail!("Unknown ai thread-create option: {other}"),
                }
            }

            Ok(AiCommand::ThreadCreate {
                title: title.ok_or_else(|| anyhow!("Missing --title"))?,
                codelab_id,
            })
        }
        "thread-delete" => Ok(AiCommand::ThreadDelete {
            thread_id: parse_required_string_flag(args, "--thread-id", "ai thread-delete")?,
        }),
        "messages" => Ok(AiCommand::Messages {
            thread_id: parse_required_string_flag(args, "--thread-id", "ai messages")?,
        }),
        "message-add" => {
            let mut thread_id = None;
            let mut file = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--thread-id" => thread_id = Some(args.next_required("--thread-id")?),
                    "--file" => file = Some(PathBuf::from(args.next_required("--file")?)),
                    "-h" | "--help" => return Err(help_error("ai message-add")),
                    other => bail!("Unknown ai message-add option: {other}"),
                }
            }

            Ok(AiCommand::MessageAdd {
                thread_id: thread_id.ok_or_else(|| anyhow!("Missing --thread-id"))?,
                file: file.ok_or_else(|| anyhow!("Missing --file"))?,
            })
        }
        _ => Err(help_error("ai")),
    }
}

fn parse_required_string_flag(args: &mut Args, flag: &str, help_topic: &str) -> Result<String> {
    let mut value = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            current if current == flag => value = Some(args.next_required(flag)?),
            "-h" | "--help" => return Err(help_error(help_topic)),
            other => bail!("Unknown option for {help_topic}: {other}"),
        }
    }
    value.ok_or_else(|| anyhow!("Missing {flag}"))
}

fn help_error(topic: &str) -> anyhow::Error {
    anyhow::Error::new(HelpRequested {
        topic: topic.to_string(),
    })
}

fn global_help_lines() -> &'static [&'static str] {
    &[
        "--base-url <url>        Backend base URL (default: OPEN_CODELABS_BASE_URL or http://localhost:8080)",
        "--session-file <path>   Session file path override",
        "--config-file <path>    CLI config path (default: ~/.open-codelabs/config.json)",
        "--profile <name>        Saved connection profile to use",
        "--json                  Print JSON instead of table/text output",
        "-h, --help              Show this help",
    ]
}

fn command_help_lines() -> &'static [&'static str] {
    &[
        "init",
        "admin settings [--gemini-api-key <key>] [--admin-password <pw>]",
        "admin updates",
        "auth login [--no-open] [--interactive]",
        "auth logout",
        "auth status",
        "connect add --name <name> --url <url> [--runtime <auto|backend|firebase|supabase>] [--activate] [--interactive]",
        "connect use [--name <name>]",
        "connect list",
        "connect status",
        "public up [--tunnel <ngrok|bore|cloudflare>] [--ngrok|--bore|--cloudflare] [--port <port>] [--log-file <path>] [--no-open]",
        "public status",
        "public down",
        "mcp serve",
        "bench <local|ops|ws> [-- <bench options...>]",
        "run [--engine <auto|docker|podman>] [--postgres] [--pull] [--open] [--interactive] [--admin-id <id>] [--admin-pw <pw>] [--data-dir <path>] [--frontend-port <port>] [--backend-port <port>] [--image-registry <registry>] [--image-namespace <namespace>] [--image-tag <tag>]",
        "ps [--service <name>]",
        "logs [--service <name>] [--tail <n>] [--no-follow]",
        "restart [--service <name>]",
        "down [--volumes]",
        "login [--admin-id <id>] [--admin-pw <pw>] [--interactive]   Legacy direct login",
        "logout                                   Legacy alias for auth logout",
        "session                                  Legacy alias for auth status",
        "codelab list",
        "codelab reference",
        "codelab get --id <id>",
        "codelab create --title <title> --description <desc> --author <author> [--private] [--guide-file <path>] [--quiz-enabled] [--require-quiz] [--require-feedback] [--require-submission]",
        "codelab update --id <id> --title <title> --description <desc> --author <author> [--private] [--guide-file <path>] [--quiz-enabled] [--require-quiz] [--require-feedback] [--require-submission]",
        "codelab delete --id <id>",
        "codelab copy --id <id>",
        "codelab export --id <id> [--output <path>]",
        "codelab import --file <zip>",
        "codelab pull --id <id> [--output <dir>] [--format <yaml|json>]",
        "codelab validate --manifest <path>",
        "codelab push --manifest <path> [--id <id>] [--upsert-by-title] [--write-id] [--dry-run] [--skip-workspace]",
        "codelab status --id <id>",
        "codelab push-steps --id <id> --file <json>",
        "backup export [--output <path>]",
        "backup inspect --file <zip>",
        "backup restore --file <zip>",
        "audit logs [--limit <n>] [--offset <n>] [--action <name>] [--codelab-id <id>]",
        "workspace create --codelab-id <id> [--structure-type <branch|folder>] [--files-json <path> | --dir <path>] [--exclude <pattern>...]",
        "workspace info --codelab-id <id>",
        "workspace download --codelab-id <id> [--output <path>]",
        "workspace delete --codelab-id <id>",
        "workspace branches --codelab-id <id>",
        "workspace branch-create --codelab-id <id> --step-number <n> [--branch-type <start|end>]",
        "workspace branch-files --codelab-id <id> --branch <name>",
        "workspace branch-read --codelab-id <id> --branch <name> --file <path>",
        "workspace branch-update --codelab-id <id> --branch <name> (--files-json <path> | --dir <path>) [--exclude <pattern>...] [--delete-json <path>] [--commit-message <message>]",
        "workspace folders --codelab-id <id>",
        "workspace folder-create --codelab-id <id> --step-number <n> (--files-json <path> | --dir <path>) [--folder-type <start|end>] [--exclude <pattern>...]",
        "workspace folder-files --codelab-id <id> --folder <name>",
        "workspace folder-read --codelab-id <id> --folder <name> --file <path>",
        "workspace folder-update --codelab-id <id> --folder <name> (--files-json <path> | --dir <path>) [--exclude <pattern>...] [--delete-json <path>]",
        "workspace sync-dir --codelab-id <id> [--structure-type <folder|branch>] [--starter-dir <path>] [--final-dir <path>] [--step-number <n>] [--final-step-number <n>] [--exclude <pattern>...]",
        "attendee join --codelab-id <id> --name <name> --code <code> [--email <email>]",
        "attendee list --codelab-id <id>",
        "attendee complete --codelab-id <id>",
        "attendee certificate [--attendee-id <id>]",
        "help request --codelab-id <id> --step-number <n>",
        "help list --codelab-id <id>",
        "help resolve --codelab-id <id> --help-id <id>",
        "feedback submit --codelab-id <id> --difficulty <1-5> --satisfaction <1-5> [--comment <text>]",
        "feedback list --codelab-id <id>",
        "materials list --codelab-id <id>",
        "materials upload --file <path>",
        "materials add --codelab-id <id> --title <title> --type <link|file> [--url <url>] [--file-path <path>]",
        "materials delete --codelab-id <id> --material-id <id>",
        "quiz list --codelab-id <id>",
        "quiz update --codelab-id <id> --file <json>",
        "quiz submit --codelab-id <id> --file <json>",
        "quiz submissions --codelab-id <id>",
        "submission list --codelab-id <id>",
        "submission file --codelab-id <id> [--attendee-id <id>] --file <path>",
        "submission link --codelab-id <id> [--attendee-id <id>] --url <url> [--title <title>]",
        "submission delete --codelab-id <id> [--attendee-id <id>] --submission-id <id>",
        "chat history --codelab-id <id>",
        "upload image --file <path>",
        "inline list --codelab-id <id> [--target-type <guide|step>] [--target-step-id <id>]",
        "inline create --codelab-id <id> --file <json>",
        "inline reply --codelab-id <id> --thread-id <id> --file <json>",
        "inline delete --codelab-id <id> --thread-id <id> --comment-id <id>",
        "ai conversations --codelab-id <id>",
        "ai stream --file <json>",
        "ai save --file <json>",
        "ai threads",
        "ai thread-create --title <title> [--codelab-id <id>]",
        "ai thread-delete --thread-id <id>",
        "ai messages --thread-id <id>",
        "ai message-add --thread-id <id> --file <json>",
    ]
}

fn environment_help_lines() -> &'static [&'static str] {
    &[
        "OPEN_CODELABS_BASE_URL",
        "OPEN_CODELABS_ADMIN_ID",
        "OPEN_CODELABS_ADMIN_PW",
        "OPEN_CODELABS_CONFIG_FILE",
        "OPEN_CODELABS_PROFILE",
        "OPEN_CODELABS_SESSION_FILE",
    ]
}

fn print_help() {
    let program_name = program_name();
    println!("Open Codelabs CLI\n");
    println!("Usage:");
    println!("  {program_name} [global options] <command>\n");

    println!("Global options:");
    for line in global_help_lines() {
        println!("  {line}");
    }

    println!("\nCommands:");
    for line in command_help_lines() {
        println!("  {line}");
    }

    println!("\nEnvironment:");
    for line in environment_help_lines() {
        println!("  {line}");
    }
}

fn print_help_topic(topic: &str) {
    let normalized_topic = topic.trim();
    let usage_lines: Vec<&str> = command_help_lines()
        .iter()
        .copied()
        .filter(|line| {
            *line == normalized_topic
                || line
                    .strip_prefix(normalized_topic)
                    .is_some_and(|rest| rest.starts_with(' '))
        })
        .collect();

    if usage_lines.is_empty() {
        print_help();
        return;
    }

    let program = program_name();
    println!("Open Codelabs CLI\n");
    println!("Usage:");
    for line in usage_lines {
        println!("  {program} {line}");
    }
    println!("\nGlobal options:");
    for line in global_help_lines() {
        println!("  {line}");
    }
    println!("\nRun `{program} --help` for the full command list.");
}

fn program_name() -> String {
    env::args()
        .next()
        .and_then(|value| {
            std::path::Path::new(&value)
                .file_name()
                .and_then(|name| name.to_str())
                .map(ToOwned::to_owned)
        })
        .unwrap_or_else(|| "oc".to_string())
}

#[derive(Debug)]
struct Args {
    items: Vec<String>,
    index: usize,
}

impl Args {
    fn new(items: Vec<String>) -> Self {
        Self { items, index: 0 }
    }

    fn next(&mut self) -> Option<String> {
        let item = self.items.get(self.index).cloned();
        if item.is_some() {
            self.index += 1;
        }
        item
    }

    fn peek(&self) -> Option<&str> {
        self.items.get(self.index).map(String::as_str)
    }

    fn next_required(&mut self, flag: &str) -> Result<String> {
        self.next()
            .ok_or_else(|| anyhow!("Missing value for {flag}"))
    }

    fn remaining(&mut self) -> Vec<String> {
        let rest = self.items[self.index..].to_vec();
        self.index = self.items.len();
        rest
    }

    fn ensure_exhausted(&self) -> Result<()> {
        if let Some(unexpected) = self.peek() {
            bail!("Unexpected argument: {unexpected}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn sample_run_command(postgres: bool) -> RunCommand {
        RunCommand {
            engine: RunEnginePreference::Auto,
            postgres,
            pull: false,
            open: false,
            admin_id: "admin".to_string(),
            admin_pw: "admin".to_string(),
            data_dir: None,
            frontend_port: 5173,
            backend_port: 8080,
            image_registry: "ghcr.io".to_string(),
            image_namespace: "jaichangpark".to_string(),
            image_tag: "latest".to_string(),
        }
    }

    #[test]
    fn render_local_stack_compose_uses_sqlite_by_default() {
        let compose = render_local_stack_compose(
            &sample_run_command(false),
            Path::new("/tmp/open-codelabs"),
            Path::new("/tmp/open-codelabs/postgres"),
        );

        assert!(compose.contains("sqlite:/app/data/sqlite.db?mode=rwc"));
        assert!(!compose.contains("open-codelabs-postgres"));
    }

    #[test]
    fn render_local_stack_compose_adds_postgres_service_when_requested() {
        let compose = render_local_stack_compose(
            &sample_run_command(true),
            Path::new("/tmp/open-codelabs"),
            Path::new("/tmp/open-codelabs/postgres"),
        );

        assert!(compose.contains("postgresql://postgres:postgres@postgres:5432/open_codelabs"));
        assert!(compose.contains("open-codelabs-postgres"));
        assert!(compose.contains("condition: service_healthy"));
    }

    #[test]
    fn local_stack_state_round_trip() {
        let dir = tempfile::tempdir().expect("temp dir");
        let runtime_dir = dir.path().join("runtime");
        fs::create_dir_all(&runtime_dir).expect("runtime dir");
        let state = LocalStackState {
            engine: RunEnginePreference::Docker,
            compose_file: runtime_dir.join("compose.yml"),
            runtime_dir: runtime_dir.clone(),
            data_dir: dir.path().join("open-codelabs"),
            frontend_url: "http://localhost:5173".to_string(),
            backend_url: "http://localhost:8080".to_string(),
            admin_url: "http://localhost:5173/login".to_string(),
            admin_id: "admin".to_string(),
            postgres: false,
        };

        save_local_stack_state(&runtime_dir, &state).expect("save state");

        let path = local_stack_state_path(&runtime_dir);
        let raw = fs::read_to_string(path).expect("read state");
        let loaded: LocalStackState = serde_json::from_str(&raw).expect("parse state");
        assert_eq!(loaded.engine, RunEnginePreference::Docker);
        assert_eq!(loaded.backend_url, "http://localhost:8080");
        assert_eq!(loaded.data_dir, dir.path().join("open-codelabs"));
    }

    #[test]
    fn remove_local_stack_data_deletes_bind_mount_directories() {
        let dir = tempfile::tempdir().expect("temp dir");
        let data_dir = dir.path().join("open-codelabs");
        for path in [
            data_dir.join("data"),
            data_dir.join("uploads"),
            data_dir.join("workspaces"),
            data_dir.join("postgres"),
        ] {
            fs::create_dir_all(&path).expect("create path");
            fs::write(path.join("marker.txt"), "test").expect("write marker");
        }
        let state = LocalStackState {
            engine: RunEnginePreference::Docker,
            compose_file: dir.path().join("compose.yml"),
            runtime_dir: dir.path().join("runtime"),
            data_dir: data_dir.clone(),
            frontend_url: "http://localhost:5173".to_string(),
            backend_url: "http://localhost:8080".to_string(),
            admin_url: "http://localhost:5173/login".to_string(),
            admin_id: "admin".to_string(),
            postgres: true,
        };

        let removed = remove_local_stack_data(&state).expect("remove local stack data");
        assert_eq!(removed.len(), 4);
        assert!(!data_dir.exists());
    }

    #[test]
    fn subcommand_help_returns_help_requested_error() {
        let mut args = Args::new(vec!["--help".to_string()]);
        let error = parse_run(&mut args).expect_err("help error");
        let help = error
            .downcast_ref::<HelpRequested>()
            .expect("help requested error");
        assert_eq!(help.topic, "run");
    }

    #[test]
    fn default_run_command_uses_expected_ports() {
        let command = default_run_command();
        assert_eq!(command.frontend_port, 5173);
        assert_eq!(command.backend_port, 8080);
        assert_eq!(command.engine, RunEnginePreference::Auto);
    }

    #[test]
    fn suggest_profile_name_from_url_prefers_local_for_localhost() {
        assert_eq!(
            suggest_profile_name_from_url("http://localhost:8080"),
            "local"
        );
        assert_eq!(
            suggest_profile_name_from_url("http://localhost:9090"),
            "local-9090"
        );
        assert_eq!(
            suggest_profile_name_from_url("https://workshop.example.com"),
            "workshop"
        );
    }

    #[test]
    fn compose_host_path_normalizes_windows_style_paths() {
        assert_eq!(
            compose_host_path_for_os(r"C:\Users\Jane Doe\open-codelabs\data", true),
            "C:/Users/Jane Doe/open-codelabs/data"
        );
    }

    #[test]
    fn format_shell_arg_quotes_windows_paths_with_spaces() {
        assert_eq!(
            format_shell_arg_for_os(
                r"C:\Users\Jane Doe\.open-codelabs\runtime\local-stack\compose.yml",
                true
            ),
            "\"C:\\Users\\Jane Doe\\.open-codelabs\\runtime\\local-stack\\compose.yml\""
        );
    }

    #[test]
    fn format_shell_arg_quotes_posix_paths_with_spaces() {
        assert_eq!(
            format_shell_arg_for_os(
                "/Users/Jane Doe/.open-codelabs/runtime/local-stack/compose.yml",
                false
            ),
            "'/Users/Jane Doe/.open-codelabs/runtime/local-stack/compose.yml'"
        );
    }

    #[test]
    fn sanitize_manifest_filename_collapses_separators() {
        assert_eq!(sanitize_manifest_filename("Hello World"), "hello_world");
        assert_eq!(sanitize_manifest_filename("Rust/Axum 101"), "rust_axum_101");
        assert_eq!(sanitize_manifest_filename("!!!"), "step");
    }

    #[test]
    fn resolve_manifest_path_accepts_directory_with_default_manifest() {
        let dir = tempfile::tempdir().expect("temp dir");
        let manifest = dir.path().join("codelab.yaml");
        fs::write(&manifest, "version: 1\n").expect("write manifest");

        let resolved = resolve_manifest_path(dir.path()).expect("resolve manifest");
        assert_eq!(resolved, manifest);
    }

    #[test]
    fn normalize_manifest_relative_path_uses_forward_slashes() {
        let path = Path::new("steps").join("01_setup.md");
        assert_eq!(normalize_manifest_relative_path(&path), "steps/01_setup.md");
    }

    #[tokio::test]
    async fn load_and_validate_minimal_manifest_with_workspace_and_duration() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::create_dir_all(dir.path().join("steps")).expect("steps dir");
        fs::create_dir_all(dir.path().join("starter/src")).expect("starter dir");
        fs::create_dir_all(dir.path().join("final/src")).expect("final dir");
        fs::write(dir.path().join("guide.md"), "# Guide\n").expect("write guide");
        fs::write(dir.path().join("steps/step_01.md"), "# Step 1\n").expect("write step");
        fs::write(dir.path().join("starter/src/main.py"), "print('hi')\n").expect("write starter");
        fs::write(dir.path().join("final/src/main.py"), "print('done')\n").expect("write final");

        let manifest_path = dir.path().join("codelab.yaml");
        fs::write(
            &manifest_path,
            r#"version: 1
title: "Harness Test"
description: "Minimal manifest with workspace"
author: "Facilitator"
guide_markdown: "guide.md"
steps:
  - title: "Step 1"
    file: "steps/step_01.md"
    duration: 15
workspace:
  structure_type: "folder"
  starter_dir: "starter"
  final_dir: "final"
"#,
        )
        .expect("write manifest");

        let report = validate_codelab_manifest_bundle(&manifest_path)
            .await
            .expect("validate manifest");
        assert_eq!(report.title, "Harness Test");
        assert_eq!(report.steps, 1);
        let ws = report.workspace.expect("workspace summary");
        assert_eq!(ws.structure_type, "folder");
        assert_eq!(ws.snapshots, 2);
        assert_eq!(ws.files, 2);

        let loaded = load_codelab_manifest(&manifest_path)
            .await
            .expect("load manifest");
        assert!(loaded.is_public);
        assert!(!loaded.quiz_enabled);
        assert_eq!(loaded.steps[0].duration, Some(15));
    }

    #[tokio::test]
    async fn validate_manifest_fails_on_missing_step_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let manifest_path = dir.path().join("codelab.yaml");
        fs::write(
            &manifest_path,
            r#"version: 1
title: "Broken"
description: "Missing step file"
author: "Facilitator"
steps:
  - title: "Step 1"
    file: "steps/missing.md"
"#,
        )
        .expect("write manifest");

        let err = validate_codelab_manifest_bundle(&manifest_path)
            .await
            .expect_err("missing step file should fail");
        assert!(err.to_string().contains("missing.md"));
    }

    #[test]
    fn load_workspace_files_from_dir_applies_excludes_and_skips_binary() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::create_dir_all(dir.path().join("src")).expect("src");
        fs::create_dir_all(dir.path().join("node_modules/pkg")).expect("node_modules");
        fs::create_dir_all(dir.path().join(".git")).expect(".git");
        fs::write(dir.path().join("src/app.ts"), "export const x = 1;\n").expect("app.ts");
        fs::write(dir.path().join("README.md"), "# Hello\n").expect("readme");
        fs::write(dir.path().join(".env"), "SECRET=123\n").expect(".env");
        fs::write(dir.path().join("node_modules/pkg/index.js"), "ignored\n").expect("ignored");
        fs::write(dir.path().join(".git/HEAD"), "ref: refs/heads/main\n").expect("git head");
        fs::write(dir.path().join("src/custom.log"), "ignored log\n").expect("custom log");
        fs::write(dir.path().join("src/image.bin"), [0xff, 0x00, 0xfe, 0x80]).expect("binary");

        let scan = load_workspace_files_from_dir(dir.path(), &["*.log".to_string()])
            .expect("scan directory");
        let paths: Vec<&str> = scan.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec!["README.md", "src/app.ts"]);
        assert_eq!(scan.skipped_files, 1);
    }

    #[test]
    fn parse_new_codelab_and_workspace_subcommands() {
        let mut validate_args = Args::new(vec![
            "validate".to_string(),
            "--manifest".to_string(),
            "output/open-codelabs".to_string(),
        ]);
        match parse_codelab(&mut validate_args).expect("parse codelab validate") {
            CodelabCommand::Validate { manifest } => {
                assert_eq!(manifest, PathBuf::from("output/open-codelabs"));
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let mut push_args = Args::new(vec![
            "push".to_string(),
            "--manifest".to_string(),
            "codelab.yaml".to_string(),
            "--upsert-by-title".to_string(),
            "--write-id".to_string(),
            "--dry-run".to_string(),
            "--skip-workspace".to_string(),
        ]);
        match parse_codelab(&mut push_args).expect("parse codelab push") {
            CodelabCommand::Push {
                manifest,
                id,
                upsert_by_title,
                write_id,
                dry_run,
                skip_workspace,
            } => {
                assert_eq!(manifest, PathBuf::from("codelab.yaml"));
                assert!(id.is_none());
                assert!(upsert_by_title);
                assert!(write_id);
                assert!(dry_run);
                assert!(skip_workspace);
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let mut status_args = Args::new(vec![
            "status".to_string(),
            "--id".to_string(),
            "lab-1".to_string(),
        ]);
        match parse_codelab(&mut status_args).expect("parse codelab status") {
            CodelabCommand::Status { id } => assert_eq!(id, "lab-1"),
            other => panic!("unexpected command: {other:?}"),
        }

        let mut sync_args = Args::new(vec![
            "sync-dir".to_string(),
            "--codelab-id".to_string(),
            "lab-1".to_string(),
            "--structure-type".to_string(),
            "folder".to_string(),
            "--starter-dir".to_string(),
            "workshop/01_starter".to_string(),
            "--final-dir".to_string(),
            "workshop/02_final".to_string(),
            "--final-step-number".to_string(),
            "3".to_string(),
            "--exclude".to_string(),
            "*.tmp".to_string(),
        ]);
        match parse_workspace(&mut sync_args).expect("parse workspace sync-dir") {
            WorkspaceCommand::SyncDir {
                codelab_id,
                structure_type,
                starter_dir,
                final_dir,
                step_number,
                final_step_number,
                exclude,
            } => {
                assert_eq!(codelab_id, "lab-1");
                assert_eq!(structure_type, "folder");
                assert_eq!(starter_dir, Some(PathBuf::from("workshop/01_starter")));
                assert_eq!(final_dir, Some(PathBuf::from("workshop/02_final")));
                assert_eq!(step_number, 1);
                assert_eq!(final_step_number, Some(3));
                assert_eq!(exclude, vec!["*.tmp".to_string()]);
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let mut conflict_args = Args::new(vec![
            "create".to_string(),
            "--codelab-id".to_string(),
            "lab-1".to_string(),
            "--files-json".to_string(),
            "files.json".to_string(),
            "--dir".to_string(),
            "./starter".to_string(),
        ]);
        assert!(parse_workspace(&mut conflict_args).is_err());
    }

    #[tokio::test]
    async fn push_codelab_manifest_supports_dry_run_write_id_upsert_and_workspace_sync() {
        let listener = match tokio::net::TcpListener::bind("127.0.0.1:0").await {
            Ok(listener) => listener,
            Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => return,
            Err(err) => panic!("bind listener: {err}"),
        };
        let addr = listener.local_addr().expect("local addr");

        struct WorkspaceBaseRestore(Option<std::ffi::OsString>);
        impl Drop for WorkspaceBaseRestore {
            fn drop(&mut self) {
                if let Some(prev) = self.0.take() {
                    std::env::set_var("WORKSPACE_BASE", prev);
                } else {
                    std::env::remove_var("WORKSPACE_BASE");
                }
            }
        }

        let _workspace_env_lock = crate::domain::services::codeserver::WORKSPACE_ENV_LOCK
            .lock()
            .await;
        let workspace_dir = tempfile::tempdir().expect("workspace dir");
        let _workspace_base_restore = WorkspaceBaseRestore(std::env::var_os("WORKSPACE_BASE"));
        std::env::set_var("WORKSPACE_BASE", workspace_dir.path());

        sqlx::any::install_default_drivers();
        let pool = sqlx::any::AnyPoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:?cache=shared")
            .await
            .expect("sqlite pool");
        crate::infrastructure::run_migrations(&pool, crate::DbKind::Sqlite)
            .await
            .expect("migrations");

        let state = std::sync::Arc::new(crate::AppState::new(
            pool,
            crate::DbKind::Sqlite,
            "admin".to_string(),
            "admin123".to_string(),
            false,
        ));
        let app = crate::create_router(state);
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await;
        });

        let base_url = format!("http://{addr}");
        let unauth_client = ApiClient::new(&base_url, None).expect("unauth client");
        let session = unauth_client
            .login_admin("admin", "admin123")
            .await
            .expect("login admin");
        let client = ApiClient::new(&base_url, Some(session)).expect("auth client");

        let bundle_dir = tempfile::tempdir().expect("bundle dir");
        fs::create_dir_all(bundle_dir.path().join("steps")).expect("steps dir");
        fs::create_dir_all(bundle_dir.path().join("starter")).expect("starter dir");
        fs::create_dir_all(bundle_dir.path().join("final")).expect("final dir");
        fs::write(bundle_dir.path().join("guide.md"), "# Guide\n").expect("guide");
        fs::write(bundle_dir.path().join("steps/step_01.md"), "# Lab 1\n").expect("step1");
        fs::write(bundle_dir.path().join("steps/step_02.md"), "# Lab 2\n").expect("step2");
        fs::write(
            bundle_dir.path().join("starter/main.py"),
            "print('start')\n",
        )
        .expect("start");
        fs::write(bundle_dir.path().join("starter/old.py"), "print('old')\n").expect("old");
        fs::write(bundle_dir.path().join("final/main.py"), "print('end')\n").expect("end");

        let manifest_path = bundle_dir.path().join("codelab.yaml");
        let yaml_body = r#"version: 1
title: "Harness E2E Lab"
description: "E2E manifest push"
author: "Facilitator"
guide_markdown: "guide.md"
steps:
  - title: "Lab 1"
    file: "steps/step_01.md"
    duration: 10
  - title: "Lab 2"
    file: "steps/step_02.md"
    duration: 20
workspace:
  structure_type: "folder"
  starter_dir: "starter"
  final_dir: "final"
"#;
        fs::write(&manifest_path, yaml_body).expect("write manifest");

        // 1. Dry-run should not create anything on server
        let dry = push_codelab_manifest(
            &client,
            &PushManifestOptions {
                manifest: manifest_path.clone(),
                id: None,
                upsert_by_title: true,
                write_id: true,
                dry_run: true,
                skip_workspace: false,
            },
        )
        .await
        .expect("dry run");
        assert!(dry.dry_run);
        assert_eq!(dry.operation, "create");
        assert_eq!(dry.workspace_snapshots, 2);
        assert!(client.list_codelabs().await.expect("list").is_empty());

        // 2. Real push with --write-id creates codelab, syncs workspace folders, and writes ID back
        let created = push_codelab_manifest(
            &client,
            &PushManifestOptions {
                manifest: manifest_path.clone(),
                id: None,
                upsert_by_title: true,
                write_id: true,
                dry_run: false,
                skip_workspace: false,
            },
        )
        .await
        .expect("push create");
        assert_eq!(created.operation, "created");
        assert!(created.workspace_synced);
        assert!(created.wrote_id);
        let codelab_id = created.codelab_id.clone().expect("codelab id");

        let reloaded = load_codelab_manifest(&manifest_path)
            .await
            .expect("reload manifest");
        assert_eq!(reloaded.id.as_deref(), Some(codelab_id.as_str()));
        assert_eq!(reloaded.steps[0].duration, Some(10));

        let folders = client
            .list_workspace_folders(&codelab_id)
            .await
            .expect("folders");
        assert_eq!(folders, vec!["step-1-start", "step-2-end"]);

        // 3. Remove starter/old.py and clear id in manifest, then re-push with --upsert-by-title
        fs::remove_file(bundle_dir.path().join("starter/old.py")).expect("remove old.py");
        fs::write(&manifest_path, yaml_body).expect("rewrite manifest without id");

        let updated = push_codelab_manifest(
            &client,
            &PushManifestOptions {
                manifest: manifest_path.clone(),
                id: None,
                upsert_by_title: true,
                write_id: false,
                dry_run: false,
                skip_workspace: false,
            },
        )
        .await
        .expect("push upsert");
        assert_eq!(updated.operation, "updated");
        assert_eq!(updated.codelab_id.as_deref(), Some(codelab_id.as_str()));
        assert_eq!(client.list_codelabs().await.expect("list").len(), 1);

        let start_files = client
            .list_workspace_folder_files(&codelab_id, "step-1-start")
            .await
            .expect("start files");
        assert_eq!(start_files, vec!["main.py"]);

        let status = fetch_codelab_status(&client, &codelab_id)
            .await
            .expect("status");
        assert_eq!(status.steps_total, 2);
        assert_eq!(status.workspace_structure.as_deref(), Some("folder"));

        server_handle.abort();
    }
}
