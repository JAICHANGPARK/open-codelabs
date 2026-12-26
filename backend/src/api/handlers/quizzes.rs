use crate::domain::models::{
    Codelab, CreateQuiz, Quiz, QuizSubmissionPayload, QuizSubmissionWithAttendee,
};
use crate::infrastructure::audit::{record_audit, AuditEntry};
use crate::infrastructure::database::AppState;
use crate::middleware::auth::AuthSession;
use crate::middleware::request_info::RequestInfo;
use crate::utils::error::{bad_request, forbidden, internal_error};
use crate::utils::validation::validate_quiz;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
};
use serde_json;
use std::sync::Arc;
use uuid::Uuid;

/// Lists quizzes for a codelab visible to the current actor.
pub async fn get_quizzes(
    State(state): State<Arc<AppState>>,
    Path(codelab_id): Path<String>,
    session: AuthSession,
) -> Result<Json<Vec<Quiz>>, (StatusCode, String)> {
    let codelab = sqlx::query_as::<_, Codelab>(&state.q("SELECT * FROM codelabs WHERE id = ?"))
        .bind(&codelab_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(internal_error)?
        .ok_or((StatusCode::NOT_FOUND, "Codelab not found".to_string()))?;
    if !can_access_codelab(&codelab, &session) {
        return Err(forbidden());
    }

    let quizzes = sqlx::query_as::<_, Quiz>(
        &state.q("SELECT * FROM quizzes WHERE codelab_id = ? ORDER BY created_at ASC"),
    )
    .bind(codelab_id)
    .fetch_all(&state.pool)
    .await
    .map_err(internal_error)?;

    Ok(Json(quizzes))
}

/// Replaces the quiz set for a codelab.
pub async fn update_quizzes(
    State(state): State<Arc<AppState>>,
    Path(codelab_id): Path<String>,
    session: AuthSession,
    info: RequestInfo,
    Json(payload): Json<Vec<CreateQuiz>>,
) -> Result<StatusCode, (StatusCode, String)> {
    let admin = session.require_admin()?;
    if payload.is_empty() {
        return Err(bad_request("quizzes payload cannot be empty"));
    }
    // Validate all quizzes before modifying persisted rows.
    for quiz in &payload {
        validate_quiz(quiz)?;
    }

    let mut tx = state.pool.begin().await.map_err(internal_error)?;

    // Delete existing quizzes
    sqlx::query(&state.q("DELETE FROM quizzes WHERE codelab_id = ?"))
        .bind(&codelab_id)
        .execute(&mut *tx)
        .await
        .map_err(internal_error)?;

    for quiz in payload {
        let id = Uuid::new_v4().to_string();
        let options_json = serde_json::to_string(&quiz.options).map_err(internal_error)?;

        let correct_answers_json = if let Some(ref answers) = quiz.correct_answers {
            Some(serde_json::to_string(answers).map_err(internal_error)?)
        } else {
            // Default to single correct answer if multiple not provided
            Some(serde_json::to_string(&vec![quiz.correct_answer]).map_err(internal_error)?)
        };

        sqlx::query(
            &state.q("INSERT INTO quizzes (id, codelab_id, question, quiz_type, options, correct_answer, correct_answers) VALUES (?, ?, ?, ?, ?, ?, ?)")
        )
        .bind(&id)
        .bind(&codelab_id)
        .bind(&quiz.question)
        .bind(quiz.quiz_type.unwrap_or_else(|| "multiple_choice".to_string()))
        .bind(&options_json)
        .bind(quiz.correct_answer)
        .bind(correct_answers_json)
        .execute(&mut *tx)
        .await
        .map_err(internal_error)?;
    }

    tx.commit().await.map_err(internal_error)?;

    record_audit(
        &state,
        AuditEntry {
            action: "quiz_update".to_string(),
            actor_type: "admin".to_string(),
            actor_id: Some(admin.sub),
            target_id: None,
            codelab_id: Some(codelab_id),
            ip: Some(info.ip),
            user_agent: info.user_agent,
            metadata: None,
        },
    )
    .await;

    Ok(StatusCode::OK)
}

/// Stores quiz submissions for the authenticated attendee.
pub async fn submit_quiz(
    State(state): State<Arc<AppState>>,
    Path(codelab_id): Path<String>,
    session: AuthSession,
    Json(payload): Json<QuizSubmissionPayload>,
) -> Result<StatusCode, (StatusCode, String)> {
    let attendee = session.require_attendee()?;
    if attendee.codelab_id.as_deref() != Some(codelab_id.as_str()) {
        return Err(forbidden());
    }
    if payload.submissions.is_empty() {
        return Err(bad_request("submissions cannot be empty"));
    }
    let mut tx = state.pool.begin().await.map_err(internal_error)?;

    // Delete previous submissions for this attendee in this codelab
    sqlx::query(&state.q("DELETE FROM quiz_submissions WHERE codelab_id = ? AND attendee_id = ?"))
        .bind(&codelab_id)
        .bind(&attendee.sub)
        .execute(&mut *tx)
        .await
        .map_err(internal_error)?;

    for sub in payload.submissions {
        let id = Uuid::new_v4().to_string();
        sqlx::query(
            &state.q("INSERT INTO quiz_submissions (id, codelab_id, attendee_id, quiz_id, answer, is_correct) VALUES (?, ?, ?, ?, ?, ?)")
        )
        .bind(&id)
        .bind(&codelab_id)
        .bind(&attendee.sub)
        .bind(&sub.quiz_id)
        .bind(&sub.answer)
        .bind(if sub.is_correct { 1 } else { 0 })
        .execute(&mut *tx)
        .await
        .map_err(internal_error)?;
    }

    tx.commit().await.map_err(internal_error)?;
    Ok(StatusCode::OK)
}

/// Lists quiz submissions with attendee metadata for admins.
pub async fn get_quiz_submissions(
    State(state): State<Arc<AppState>>,
    Path(codelab_id): Path<String>,
    session: AuthSession,
) -> Result<Json<Vec<QuizSubmissionWithAttendee>>, (StatusCode, String)> {
    session.require_admin()?;
    let submissions = sqlx::query_as::<_, QuizSubmissionWithAttendee>(
        &state.q("SELECT qs.*, a.name as attendee_name FROM quiz_submissions qs JOIN attendees a ON qs.attendee_id = a.id WHERE qs.codelab_id = ? ORDER BY qs.created_at DESC")
    )
    .bind(codelab_id)
    .fetch_all(&state.pool)
    .await
    .map_err(internal_error)?;

    Ok(Json(submissions))
}

fn can_access_codelab(codelab: &Codelab, session: &AuthSession) -> bool {
    match &session.claims {
        Some(claims) if claims.role == "admin" => true,
        Some(claims)
            if claims.role == "attendee"
                && claims.codelab_id.as_deref() == Some(codelab.id.as_str()) =>
        {
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::middleware::auth::{AuthSession, SessionClaims};

    fn session(role: &str, codelab_id: Option<&str>) -> AuthSession {
        AuthSession {
            claims: Some(SessionClaims {
                sub: "u1".to_string(),
                role: role.to_string(),
                codelab_id: codelab_id.map(|v| v.to_string()),
                iss: "test".to_string(),
                aud: "test".to_string(),
                iat: 0,
                exp: 1_000_000,
            }),
            admin_claims: None,
            attendee_claims: None,
        }
    }

    fn codelab(id: &str) -> Codelab {
        Codelab {
            id: id.to_string(),
            title: "t".to_string(),
            description: "d".to_string(),
            author: "a".to_string(),
            is_public: 1,
            quiz_enabled: 0,
            require_quiz: 0,
            require_feedback: 0,
            require_submission: 0,
            guide_markdown: None,
            created_at: None,
        }
    }

    #[test]
    fn can_access_codelab_respects_role_and_membership() {
        let lab = codelab("lab-1");
        assert!(can_access_codelab(&lab, &session("admin", None)));
        assert!(can_access_codelab(
            &lab,
            &session("attendee", Some("lab-1"))
        ));
        assert!(!can_access_codelab(
            &lab,
            &session("attendee", Some("other-lab"))
        ));
        assert!(!can_access_codelab(&lab, &session("guest", None)));
    }

    #[tokio::test]
    async fn update_quizzes_preserves_existing_rows_on_invalid_payload() {
        use crate::infrastructure::database::{run_migrations, AppState, DbKind};
        use sqlx::any::AnyPoolOptions;

        sqlx::any::install_default_drivers();
        let pool = AnyPoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        run_migrations(&pool, DbKind::Sqlite).await.unwrap();
        let state = Arc::new(AppState::new(
            pool,
            DbKind::Sqlite,
            "admin".to_string(),
            "pw".to_string(),
            false,
        ));

        sqlx::query(&state.q(
            "INSERT INTO codelabs (id, title, description, author) VALUES ('lab-1', 't', 'd', 'a')",
        ))
        .execute(&state.pool)
        .await
        .unwrap();
        sqlx::query(&state.q(
            "INSERT INTO quizzes (id, codelab_id, question, options, correct_answer) VALUES ('q-1', 'lab-1', 'Existing?', '[\"A\",\"B\"]', 0)",
        ))
        .execute(&state.pool)
        .await
        .unwrap();

        let admin = SessionClaims {
            sub: "admin-1".to_string(),
            role: "admin".to_string(),
            codelab_id: None,
            iss: "test".to_string(),
            aud: "test".to_string(),
            iat: 0,
            exp: 1_000_000,
        };
        let admin_session = AuthSession {
            claims: Some(admin.clone()),
            admin_claims: Some(admin),
            attendee_claims: None,
        };
        let info = RequestInfo {
            ip: "127.0.0.1".to_string(),
            user_agent: None,
        };

        let invalid_payload = vec![
            CreateQuiz {
                question: "Valid?".to_string(),
                quiz_type: Some("multiple_choice".to_string()),
                options: vec!["A".to_string(), "B".to_string()],
                correct_answer: 0,
                correct_answers: None,
            },
            CreateQuiz {
                question: "   ".to_string(),
                quiz_type: Some("multiple_choice".to_string()),
                options: vec!["A".to_string()],
                correct_answer: 5,
                correct_answers: None,
            },
        ];

        let res = update_quizzes(
            State(state.clone()),
            Path("lab-1".to_string()),
            admin_session,
            info,
            Json(invalid_payload),
        )
        .await;
        assert!(res.is_err());

        let count: i64 =
            sqlx::query_scalar(&state.q("SELECT COUNT(*) FROM quizzes WHERE codelab_id = 'lab-1'"))
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert_eq!(count, 1);
    }
}
