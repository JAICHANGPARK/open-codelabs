# 백엔드 구조

Rust Axum 기반 Backend 아키텍처를 설명합니다.

## 디렉토리 구조

```
backend/
├── src/
│   ├── main.rs              # 엔트리 포인트
│   ├── lib.rs               # 공용 모듈
│   ├── api/                 # 라우팅 및 핸들러
│   │   ├── mod.rs
│   │   ├── routes.rs
│   │   └── handlers/
│   │       ├── admin.rs
│   │       ├── ai.rs
│   │       ├── attendees.rs
│   │       ├── audit.rs
│   │       ├── backup.rs
│   │       ├── cli.rs
│   │       ├── codelabs.rs
│   │       ├── codeserver.rs
│   │       ├── feedback.rs
│   │       ├── inline_comments.rs
│   │       ├── materials.rs
│   │       ├── quizzes.rs
│   │       ├── submissions.rs
│   │       ├── upload.rs
│   │       └── websocket.rs
│   ├── cli/                 # `oc` CLI 구현
│   ├── mcp/                 # `oc mcp serve` (rmcp) 서버
│   ├── domain/              # 도메인 모델/서비스
│   │   ├── mod.rs
│   │   ├── models.rs
│   │   └── services/
│   ├── infrastructure/      # DB, 감사 로그 등 인프라
│   │   ├── mod.rs
│   │   ├── config.rs
│   │   ├── database.rs
│   │   └── audit.rs
│   ├── middleware/          # 인증/보안/레이트리밋
│   │   ├── mod.rs
│   │   ├── auth.rs
│   │   ├── request_info.rs
│   │   ├── rate_limit.rs
│   │   └── security.rs
│   └── utils/               # 유틸리티
│       ├── mod.rs
│       ├── crypto.rs
│       ├── error.rs
│       └── validation.rs
├── migrations/              # SQLite 마이그레이션
├── migrations-postgres/     # PostgreSQL 마이그레이션
├── tests/                   # 통합 테스트
└── Cargo.toml               # 의존성
```

## 핵심 컴포넌트

### 1. Router
HTTP 라우팅 및 미들웨어

### 2. Handlers
비즈니스 로직 처리

### 3. Domain
핵심 모델 및 도메인 서비스

### 4. Infrastructure
DB 연결, 감사 로그 등 인프라 구성

### 5. Middleware
세션 인증, CSRF, 보안 헤더, 레이트 리밋

### 6. WebSocket
실시간 통신 (`broadcast::channel(64)`). 연결 종료 시 태스크 회수 후 빈 채널 및 마지막 관리자 세션의 화면 공유 상태를 자동 정리합니다.

### 7. 성능 및 저메모리 최적화
- **HTTP Gzip 압축**: `tower-http` `CompressionLayer` 적용 (SSE `text/event-stream` 제외)
- **요청 바디 제한 스코핑**: 전역 기본 `16 MB`, 대용량 업로드/백업/임포트/제출 라우트에만 `200 MB` 허용
- **레이트 리미터 상한**: 주기적 만료 정리(`prune_expired`) + `RATE_LIMIT_MAX_BUCKETS`(기본 `10_000`) 상한
- **SQLite PRAGMA 튜닝**: `WAL`, `synchronous=NORMAL`, `busy_timeout=5000`, `cache_size=-SQLITE_CACHE_KB`(기본 `2000` KiB), `mmap_size=0`
- **런타임 제어**: `TOKIO_WORKER_THREADS`(기본 `clamp(cores, 1, 4)`), `DB_MAX_CONNECTIONS`(기본 SQLite `4` / Postgres `5`), `[profile.release]` `opt-level = "s"`, `lto = "thin"`, `strip = "symbols"`

## 다음 단계

- [API 레퍼런스](../specification/api-reference.md)
- [코드 예제](../code-guide/backend-examples.md)
