# Backend Architecture

This document describes the Rust Axum backend architecture.

## Directory structure

```
backend/
|-- src/
|   |-- main.rs              # entry point
|   |-- lib.rs               # shared modules
|   |-- api/                 # routing and handlers
|   |   |-- mod.rs
|   |   |-- routes.rs
|   |   `-- handlers/
|   |       |-- admin.rs
|   |       |-- ai.rs
|   |       |-- attendees.rs
|   |       |-- audit.rs
|   |       |-- backup.rs
|   |       |-- cli.rs
|   |       |-- codelabs.rs
|   |       |-- codeserver.rs
|   |       |-- feedback.rs
|   |       |-- inline_comments.rs
|   |       |-- materials.rs
|   |       |-- quizzes.rs
|   |       |-- submissions.rs
|   |       |-- upload.rs
|   |       `-- websocket.rs
|   |-- cli/                 # `oc` CLI implementation
|   |-- mcp/                 # `oc mcp serve` (rmcp) server
|   |-- domain/              # domain models/services
|   |   |-- mod.rs
|   |   |-- models.rs
|   |   `-- services/
|   |-- infrastructure/      # DB, audit logs
|   |   |-- mod.rs
|   |   |-- config.rs
|   |   |-- database.rs
|   |   `-- audit.rs
|   |-- middleware/          # auth/security/rate limit
|   |   |-- mod.rs
|   |   |-- auth.rs
|   |   |-- request_info.rs
|   |   |-- rate_limit.rs
|   |   `-- security.rs
|   `-- utils/               # utilities
|       |-- mod.rs
|       |-- crypto.rs
|       |-- error.rs
|       `-- validation.rs
|-- migrations/              # SQLite migrations
|-- migrations-postgres/     # PostgreSQL migrations
|-- tests/                   # integration tests
`-- Cargo.toml               # dependencies
```

## Core components

### 1. Router
HTTP routing and middleware.

### 2. Handlers
Business logic.

### 3. Domain
Core models and domain services.

### 4. Infrastructure
DB connection, audit logs, and other infra.

### 5. Middleware
Session auth, CSRF, security headers, rate limiting.

### 6. WebSocket
Real-time communication (`broadcast::channel(64)`). On disconnect, tasks are joined and idle room channels plus the last admin's screen-share state are cleaned up automatically.

### 7. Performance & Low-Memory Optimizations
- **HTTP Gzip compression**: `tower-http` `CompressionLayer` (excludes SSE `text/event-stream`)
- **Scoped body limits**: `16 MB` global default, `200 MB` reserved for large upload, backup, import, and submission routes
- **Bounded rate limiter**: periodic `prune_expired()` cleanup + `RATE_LIMIT_MAX_BUCKETS` cap (default `10_000`)
- **SQLite PRAGMAs**: `WAL`, `synchronous=NORMAL`, `busy_timeout=5000`, `cache_size=-SQLITE_CACHE_KB` (default `2000` KiB), `mmap_size=0`
- **Runtime controls**: `TOKIO_WORKER_THREADS` (default `clamp(cores, 1, 4)`), `DB_MAX_CONNECTIONS` (default `4` SQLite / `5` Postgres), and `[profile.release]` `opt-level = "s"`, `lto = "thin"`, `strip = "symbols"`

## Next steps

- [API reference](../specification/api-reference.md)
- [Backend code examples](../code-guide/backend-examples.md)
