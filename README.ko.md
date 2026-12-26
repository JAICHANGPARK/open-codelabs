# Open Codelabs (핸즈온 시스템)

[![Rust](https://img.shields.io/badge/rust-v1.75+-orange.svg)](https://www.rust-lang.org/)
[![Svelte](https://img.shields.io/badge/svelte-v5-ff3e00.svg)](https://svelte.dev/)
[![Bun](https://img.shields.io/badge/bun-v1.0+-black.svg)](https://bun.sh/)
[![Docker](https://img.shields.io/badge/docker-blue.svg)](https://www.docker.com/)
[![Firebase](https://img.shields.io/badge/firebase-yellow.svg)](https://firebase.google.com/)
[![Supabase](https://img.shields.io/badge/supabase-3FCF8E.svg)](https://supabase.com/)

**Open Codelabs**는 Google Codelab 스타일의 핸즈온 세션을 손쉽게 운영하고 관리할 수 있도록 설계된 오픈 소스 플랫폼입니다. 최신 기술 스택으로 구축되었으며, 퍼실리테이터(관리자)와 참가자
역할을 모두 지원합니다. 콘텐츠는 Markdown으로 직접 관리하거나 AI를 통해 자동으로 생성할 수 있습니다.

[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [中文](README.zh.md)

![Open Codelabs Hero](docs/imgs/20260208-rzac.png)

---

## 🚀 주요 특징

- **퍼실리테이터 & 참가자 분리**: 관리자는 코드랩을 생성 및 관리하고, 참가자는 정교하게 설계된 UI를 통해 단계를 따라갈 수 있습니다.
- **AI 코드랩 생성기**: Google Gemini AI를 사용하여 소스 코드나 참조 문서로부터 전문가 수준의 코드랩을 자동으로 생성하며, 이전 대화 맥락을 유지하는 기능을 지원합니다.
- **감사 로그 및 백업**: 관리자의 주요 활동을 상세하게 기록하는 감사 로그(Audit Logs)와 시스템 데이터를 손쉽게 관리할 수 있는 백업 및 복구 기능을 제공합니다.
- **Code Server 워크스페이스(선택)**: 코드랩별 code-server 워크스페이스를 만들고 단계별 스냅샷(브랜치/폴더 모드)과 다운로드를 지원합니다.
- **퀴즈·피드백·수료증**: 퀴즈와 피드백 제출을 수료 조건으로 설정하고, 검증 URL이 포함된 수료증을 자동 발급합니다.
- **준비 가이드 & 자료 관리**: 사전 준비 가이드를 직접 작성하거나 AI로 생성하고, 링크/파일을 한 곳에서 배포합니다.
- **라이브 워크숍 도구**: 실시간 채팅/DM, 실시간 도움 요청 처리 큐, 수료증 보유자 전용 룰렛 추첨 기능을 제공합니다.
- **양방향 라이브 화면 공유**: 퍼실리테이터가 자신의 화면을 모든 참석자에게 중계하는 동시에, 참석자들의 화면을 실시간 그리드 뷰로 모니터링할 수 있습니다. 참석자용 크기 조절 PiP와 퍼실리테이터용 상세 보기(Enlarge) 기능을 지원합니다.
- **멀티 런타임 지원**: 로컬/프라이빗 세션을 위한 **Rust (Axum) + SQLite** 백엔드 실행 또는 서버리스 환경을 위한 **Firebase (Firestore/Hosting)** 또는 **Supabase** 배포를 지원합니다.
- **Google Codelab Look & Feel**: 익숙하고 가독성 높은 구글 스타일의 디자인을 차용했습니다.
- **간편한 외부 공개**: `ngrok`, `bore`, `cloudflared`(Cloudflare Tunnel) 통합 스크립트를 통해 로컬 서버를 즉시 외부에 공개하고 QR 코드로 접속할 수 있게 지원합니다.
- **다국어 지원**: 글로벌 워크숍 운영을 위한 i18n 지원이 내장되어 있습니다 (한국어, 영어, 일본어, 중국어).

---

## ⚡ 퀵스타트 (Quickstart)

단 몇 초 만에 시스템을 실행해보세요:

```bash
# 저장소 복제
git clone https://github.com/JAICHANGPARK/open-codelabs.git
cd open-codelabs

# Docker Compose로 시작
docker compose up --build
```

CLI 중심으로 시작하려면 `oc`를 설치한 뒤 로컬 스택 실행 또는 기존 서버 연결을 질문형으로 진행할 수 있습니다.

```bash
cargo install --path backend --bin oc
oc init
```

`oc`의 설치, 삭제, 런타임 정리 방법은 [설치 가이드](docs/getting-started/installation.md)와 [CLI 레퍼런스](docs/user-guide/cli.md)에 정리되어 있습니다.

### 🦭 Podman 사용자 가이드

Podman을 사용하는 경우 `podman-compose`를 사용할 수 있습니다:

```bash
podman-compose up --build
```

또는 Podman의 Docker 호환 레이어를 사용하세요.

---

## 💻 CLI (`oc`)

질문형 온보딩으로 시작하려면:

```bash
cargo install --path backend --bin oc
oc init
```

`oc init`은 화살표 이동, 스페이스 멀티 선택, 숨김 비밀번호 입력을 포함한 인터랙티브 터미널 흐름으로 로컬 스택 실행, 기존 서버 연결, profile 저장, 브라우저 인증까지 이어집니다.

로컬 스택만 바로 띄우려면:

```bash
oc run --open
```

인터랙티브 터미널에서 `oc run`만 실행하면 엔진 선택과 startup 옵션 토글도 같은 방식으로 진행할 수 있습니다.

Open Codelabs를 MCP 서버로 노출하려면:

```bash
oc mcp serve
```

`oc mcp serve`는 현재 `oc` profile과 session을 재사용해서 stdio MCP 서버를 띄웁니다. 그래서 Claude Desktop, Codex, Cursor 같은 MCP host에서 codelab, guide, steps를 바로 읽을 수 있고, 퍼실리테이터/작성자용 prompt 템플릿도 바로 재사용할 수 있으며, 관리자 세션이 있으면 일부 관리 작업도 수행할 수 있습니다. 자세한 명령 설명은 [CLI 레퍼런스](docs/user-guide/cli.md), host 설정 예시는 [MCP 서버 가이드](docs/user-guide/mcp.md)를 참고하면 됩니다.

제거할 때는 설치 방식에 맞춰 아래 순서로 정리하면 됩니다.

```bash
oc down --volumes
cargo uninstall backend
rm -rf ~/.open-codelabs
```

Windows PowerShell에서는 설정과 세션 정리를 이렇게 할 수 있습니다.

```powershell
oc down --volumes
cargo uninstall backend
Remove-Item -Recurse -Force "$HOME\\.open-codelabs"
```

직접 빌드했거나 release 바이너리를 따로 복사했다면 `PATH`에 넣은 `oc` 파일도 함께 삭제해야 합니다. 자세한 설명은 [설치 가이드](docs/getting-started/installation.md)를 참고하세요.

---

## 🛠 기술 스택

### Frontend

- **Framework**: [SvelteKit 3 + Svelte 5](https://svelte.dev/) (Vite 8 + TypeScript)
- **Runtime**: [Bun](https://bun.sh/)
- **Styling**: Tailwind CSS 4.0
- **State Management**: Svelte Runes
- **i18n**: `svelte-i18n`

### Backend (자체 호스팅)

- **Language**: [Rust](https://www.rust-lang.org/)
- **Framework**: Axum (Tokio stack)
- **Database**: SQLite & PostgreSQL (via [SQLx](https://github.com/launchbadge/sqlx))

### Cloud (서버리스 옵션)

- **Platform**: [Firebase](https://firebase.google.com/) (Hosting, Firestore, Storage) 또는 [Supabase](https://supabase.com/) (Postgres, Auth, Storage, Realtime)

---

## 📂 프로젝트 구조

```text
open-codelabs/
├── backend/          # Rust Axum API 서버
│   ├── src/          # API 로직
│   └── migrations/   # 데이터베이스 마이그레이션
├── frontend/         # SvelteKit 클라이언트
│   ├── src/          # 컴포넌트, 라우트 및 라이브러리
│   └── static/       # 정적 에셋
├── docs/             # 문서 (MkDocs)
├── docker-compose.yml # 전체 시스템 오케스트레이션
└── run-public.sh     # 공개 배포 스크립트 (ngrok/bore/cloudflare)
```

---

## 🚦 시작하기

### 사전 준비 사항

- [Docker](https://www.docker.com/) & Docker Compose
- [Bun](https://bun.sh/) (로컬 개발용)
- [Rust](https://www.rust-lang.org/) (로컬 백엔드 개발용)

### 1. Docker로 실행 (권장)

가장 간단하게 전체 시스템을 실행하는 방법입니다.

> **참고**: 기본적으로 데이터는 호스트 머신의 `~/open-codelabs` 폴더에 저장됩니다. 저장 위치를 변경하려면 루트 디렉토리의 `.env` 파일에서 `DATA_VOLUME_PATH`를 수정하세요.
> - **macOS/Linux**: `~/open-codelabs`
> - **Windows**: `C:/open-codelabs` (슬래시 `/` 사용 권장)

```bash
docker compose up --build
```

- **Frontend**: [http://localhost:5173](http://localhost:5173)
- **Backend API**: [http://localhost:8080](http://localhost:8080)

Docker Compose에서 PostgreSQL도 함께 띄우려면 기본 `.env`는 그대로 두고 override 파일과 함께 실행하면 됩니다. override 파일이 backend를 내장 `postgres` 서비스로 연결하며, 세부 값은 `.env.sample`의 `POSTGRES_*` 항목으로 조정할 수 있습니다.

```bash
docker compose -f docker-compose.yml -f docker-compose.postgres.yml up --build
```

저메모리 클라우드·저사양 환경(서비스별 `256m` 메모리 / `1.0` CPU 제한)에서는 아래 override 프로파일을 함께 사용하세요:

```bash
docker compose -f docker-compose.yml -f docker-compose.low-memory.yml up -d
```

### 2. 로컬 개발 환경

#### Backend

```bash
cd backend
# .env 파일 생성 (DATABASE_URL=sqlite:data/sqlite.db?mode=rwc)
# 또는 PostgreSQL 사용: DATABASE_URL=postgresql://postgres:postgres@localhost:5432/open_codelabs
# 필수: ADMIN_ID, ADMIN_PW
cargo run
```

#### Frontend

```bash
cd frontend
bun install
# .env 파일 생성 (VITE_API_URL=http://localhost:8080)
bun run dev
```

#### 로컬 품질 점검 및 Git 훅 (Shift-Left)

```bash
bash scripts/install-hooks.sh            # pre-commit / pre-push 훅 활성화
bash scripts/shift-left-check.sh --full  # 시크릿 스캔, fmt, clippy, 테스트, 빌드
```

### 3. 환경 변수 (.env)

Docker Compose는 리포지토리 루트의 `.env`를 읽습니다. `.env.sample`을 복사해 `.env`로 만들고 필요한 값만 수정하세요.

**Backend**
- `DATABASE_URL`: SQLx 연결 문자열 (sqlite/postgres). 예: `sqlite:/app/data/sqlite.db?mode=rwc`, `postgresql://postgres:postgres@postgres:5432/open_codelabs`.
- `ADMIN_ID`: 관리자 로그인 아이디.
- `ADMIN_PW`: 관리자 로그인 비밀번호; 프론트에서 암호화한 Gemini API 키 복호화에도 사용.
- `ALLOWED_GEMINI_MODELS`: 허용할 Gemini 모델 ID 목록(쉼표 구분, 기본 모델: `gemini-helium`).
- `DB_MAX_CONNECTIONS` / `SQLITE_CACHE_KB` / `TOKIO_WORKER_THREADS` / `RATE_LIMIT_MAX_BUCKETS`: 저메모리 런타임 튜닝 옵션.
- `POSTGRES_DB` / `POSTGRES_USER` / `POSTGRES_PASSWORD` / `POSTGRES_PORT` / `POSTGRES_DATA_PATH`: `docker-compose.postgres.yml`에서 사용하는 값입니다.

**AI**
- `GEMINI_API_KEY`: 관리자 키가 없을 때 사용할 기본 Gemini API 키.

**Frontend**
- `VITE_API_URL`: 백엔드 API 기본 URL.
- `VITE_ADMIN_ENCRYPTION_PASSWORD`: 백엔드 `ADMIN_PW`와 동일해야 합니다.

---

## 🤖 AI 코드랩 생성기

Open Codelabs에는 코드를 구조화된 튜토리얼로 변환하는 AI 생성기가 내장되어 있습니다.

1. 설정에서 Gemini API 키를 입력합니다.
2. 소스 코드나 기술 설명을 제공합니다.
3. AI가 각 단계, 설명 및 검증 과정을 자동으로 생성합니다.
4. **대화 기록 유지**: AI 생성 시 대화 맥락이 유지되어 보다 정교한 품질 수정이 가능합니다.

---

## 🧭 퍼실리테이터 툴킷 (신규)
- **라이브 모드**: 참석자 진행률 실시간 트래킹, 채팅/DM, 도움 요청 즉시 처리.
- **화면 공유 모니터링**: 모든 참석자의 화면을 그리드 뷰로 확인합니다. 특정 화면을 크게 확대하여 상세 원격 기술 지원을 제공할 수 있습니다.
- **감사 로그**: 로그인, 코드랩 생성, 설정 변경 등 관리자 활동 추적.
- **백업 및 복구**: 관리자 패널에서 시스템 전체 상태를 손쉽게 내보내고 가져올 수 있습니다.
- **퀴즈 & 피드백**: 수료 조건 설정 및 결과 집계.
- **준비 가이드 & 자료**: 세션 전 준비 가이드를 작성하고 자료를 배포.
- **수료증 룰렛 추첨**: 수료증 발급이 완료된 참석자 대상 추첨.

---

## 🌐 외부 공개하기 (ngrok / bore / cloudflare)

로컬 장비에서 워크숍을 진행할 때 `run-public.sh` 스크립트를 사용하여 외부 접속 주소를 생성할 수 있습니다.

```bash
chmod +x run-public.sh
./run-public.sh --ngrok  # ngrok 사용
# 또는
./run-public.sh --bore   # bore 사용 (Rust 기반)
# 또는
./run-public.sh --cloudflare  # Cloudflare Tunnel 사용
```

---

## 📚 문서

전체 문서는 GitHub Pages에서 확인할 수 있습니다:
**[📖 Open Codelabs 문서 보기](https://JAICHANGPARK.github.io/open-codelabs/)**

추가 가이드:
- [CLI 설치 및 삭제 가이드](docs/getting-started/installation.md)
- [CLI 레퍼런스](docs/user-guide/cli.md)
- [Code Server 워크스페이스 설정](docs/CODE_SERVER_SETUP.md)

---

## 📄 라이선스

이 프로젝트는 [Apache License 2.0](LICENSE)를 따릅니다.
