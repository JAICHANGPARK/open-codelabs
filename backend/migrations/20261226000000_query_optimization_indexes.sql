-- Composite indexes aligned with hot WHERE / ORDER BY query patterns
-- for low-memory / low-spec SQLite and PostgreSQL deployments.

CREATE INDEX IF NOT EXISTS idx_codelabs_is_public
    ON codelabs (is_public);

CREATE INDEX IF NOT EXISTS idx_steps_codelab_step_number
    ON steps (codelab_id, step_number);

CREATE INDEX IF NOT EXISTS idx_attendees_codelab_name
    ON attendees (codelab_id, name);

CREATE INDEX IF NOT EXISTS idx_attendees_codelab_created
    ON attendees (codelab_id, created_at);

CREATE INDEX IF NOT EXISTS idx_help_requests_codelab_created
    ON help_requests (codelab_id, created_at);

CREATE INDEX IF NOT EXISTS idx_chat_messages_codelab_created
    ON chat_messages (codelab_id, created_at);

CREATE INDEX IF NOT EXISTS idx_materials_codelab_created
    ON materials (codelab_id, created_at);

CREATE INDEX IF NOT EXISTS idx_quizzes_codelab_created
    ON quizzes (codelab_id, created_at);

CREATE INDEX IF NOT EXISTS idx_quiz_submissions_codelab_attendee
    ON quiz_submissions (codelab_id, attendee_id);

CREATE INDEX IF NOT EXISTS idx_quiz_submissions_codelab_created
    ON quiz_submissions (codelab_id, created_at);

CREATE INDEX IF NOT EXISTS idx_submissions_codelab_attendee_created
    ON submissions (codelab_id, attendee_id, created_at);

CREATE INDEX IF NOT EXISTS idx_submissions_codelab_created
    ON submissions (codelab_id, created_at);

CREATE INDEX IF NOT EXISTS idx_feedback_codelab_created
    ON feedback (codelab_id, created_at);

CREATE INDEX IF NOT EXISTS idx_audit_logs_created
    ON audit_logs (created_at);

CREATE INDEX IF NOT EXISTS idx_audit_logs_codelab_action_created
    ON audit_logs (codelab_id, action, created_at);

CREATE INDEX IF NOT EXISTS idx_audit_logs_action_created
    ON audit_logs (action, created_at);

CREATE INDEX IF NOT EXISTS idx_ai_conversations_codelab_created
    ON ai_conversations (codelab_id, created_at);

CREATE INDEX IF NOT EXISTS idx_ai_threads_user_type_updated
    ON ai_threads (user_id, user_type, updated_at);

CREATE INDEX IF NOT EXISTS idx_ai_threads_codelab
    ON ai_threads (codelab_id);

CREATE INDEX IF NOT EXISTS idx_ai_messages_thread_created
    ON ai_messages (thread_id, created_at);

CREATE INDEX IF NOT EXISTS idx_inline_comment_threads_codelab_created
    ON inline_comment_threads (codelab_id, created_at);

CREATE INDEX IF NOT EXISTS idx_inline_comment_messages_codelab_created
    ON inline_comment_messages (codelab_id, created_at);
