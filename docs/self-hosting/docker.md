# Docker로 배포하기

Docker를 사용하여 Open Codelabs를 배포하는 완전한 가이드입니다.

## 기본 배포

### docker-compose.yml 구조

프로젝트의 `docker-compose.yml` 파일:

```yaml
services:
  backend:
    build: ./backend
    image: open-codelabs-backend
    container_name: open-codelabs-backend
    ports:
      - "8080:8080"
    environment:
      - DATABASE_URL=${DATABASE_URL}
      - ADMIN_ID=${ADMIN_ID}
      - ADMIN_PW=${ADMIN_PW}
      - DB_MAX_CONNECTIONS=${DB_MAX_CONNECTIONS:-4}
      - SQLITE_CACHE_KB=${SQLITE_CACHE_KB:-2000}
      - TOKIO_WORKER_THREADS=${TOKIO_WORKER_THREADS:-2}
      - RUST_LOG=${RUST_LOG:-backend=info,tower_http=info}
    volumes:
      - ${DATA_VOLUME_PATH}/data:/app/data
      - ${DATA_VOLUME_PATH}/uploads:/app/static/uploads
      - ${DATA_VOLUME_PATH}/workspaces:/app/workspaces

  frontend:
    build:
      context: ./frontend
      args:
        VITE_API_URL: ${VITE_API_URL}
        VITE_ADMIN_ENCRYPTION_PASSWORD: ${ADMIN_PW}
    image: open-codelabs-frontend
    container_name: open-codelabs-frontend
    ports:
      - "${FRONTEND_PORT}:${FRONTEND_PORT}"
    environment:
      - VITE_API_URL=${VITE_API_URL}
      - VITE_ADMIN_ENCRYPTION_PASSWORD=${ADMIN_PW}
      - PORT=${FRONTEND_PORT}
      - HOST=${FRONTEND_HOST}
      - PROTOCOL_HEADER=x-forwarded-proto
      - HOST_HEADER=x-forwarded-host
    depends_on:
      - backend
```

### 기본 실행

```bash
# 빌드 및 실행
docker compose up --build

# 백그라운드 실행
docker compose up -d

# 저메모리 클라우드 / 저사양 환경 프로파일 (서비스별 256m RAM / 1.0 CPU)
docker compose -f docker-compose.yml -f docker-compose.low-memory.yml up -d

# 로그 확인
docker compose logs -f

# 중지
docker compose down
```

!!! note
    환경에 따라 `docker compose` 대신 `docker-compose`를 사용할 수 있습니다.

## GitHub Container Registry 이미지 사용

로컬 빌드 대신 GHCR 이미지를 사용할 수 있습니다. `docker-compose.images.yml`을 이용하세요.

### 1. 환경 변수 준비

프로젝트 루트에 `.env`를 만들고 아래 값을 설정합니다.

```bash
IMAGE_REGISTRY=ghcr.io
IMAGE_NAMESPACE=open-codelabs
IMAGE_TAG=latest

DATA_VOLUME_PATH=./backend
DATABASE_URL=sqlite:/app/data/sqlite.db?mode=rwc
ADMIN_ID=admin
ADMIN_PW=admin123

FRONTEND_PORT=5173
FRONTEND_HOST=0.0.0.0
VITE_API_URL=http://localhost:8080
```

### 2. 실행

```bash
docker compose -f docker-compose.images.yml up -d
```

!!! tip
    `IMAGE_TAG`를 `latest` 대신 릴리스 태그로 지정하면 버전을 고정할 수 있습니다.

## Backend Dockerfile

`backend/Dockerfile`:

```dockerfile
FROM rust:1-slim-bookworm AS builder

WORKDIR /app
RUN apt-get update && apt-get install -y pkg-config libssl-dev cmake build-essential && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock ./
# Create dummy lib/bin targets to warm the dependency cache
RUN mkdir -p src/bin && \
    touch src/lib.rs && \
    echo "fn main() {}" > src/main.rs && \
    echo "fn main() {}" > src/bin/local_bench.rs && \
    echo "fn main() {}" > src/bin/oc.rs && \
    echo "fn main() {}" > src/bin/ops_bench.rs && \
    echo "fn main() {}" > src/bin/ws_bench.rs
RUN cargo build --release
RUN rm -rf src target/release/deps/libbackend* target/release/deps/backend* target/release/deps/oc* target/release/deps/local_bench* target/release/deps/ops_bench* target/release/deps/ws_bench*

COPY src ./src
COPY migrations ./migrations
COPY migrations-postgres ./migrations-postgres
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y libssl3 ca-certificates git tar && rm -rf /var/lib/apt/lists/*
WORKDIR /app
RUN mkdir -p /app/data /app/static/uploads /app/workspaces && chmod -R 777 /app/static /app/data /app/workspaces
COPY --from=builder /app/target/release/backend /usr/local/bin/backend

EXPOSE 8080
CMD ["backend"]
```

### 주요 특징

- **Multi-stage build**: 최종 이미지 크기 최소화
- **Release mode**: `[profile.release]` (`opt-level = "s"`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`) 적용
- **런타임 의존성만 포함**: Rust 컴파일러 불필요
- **SQLite / PostgreSQL 마이그레이션 포함**: 자동 DB 초기화

## Frontend Dockerfile

`frontend/Dockerfile`:

```dockerfile
FROM oven/bun:1 AS base
WORKDIR /usr/src/app

FROM base AS install
RUN mkdir -p /temp/dev /temp/prod
COPY package.json bun.lock /temp/dev/
RUN cd /temp/dev && bun install --frozen-lockfile
COPY package.json bun.lock /temp/prod/
RUN cd /temp/prod && bun install --frozen-lockfile --production

FROM base AS prerelease
ARG VITE_API_URL
ARG VITE_ADMIN_ENCRYPTION_PASSWORD
ENV VITE_API_URL=${VITE_API_URL}
ENV VITE_ADMIN_ENCRYPTION_PASSWORD=${VITE_ADMIN_ENCRYPTION_PASSWORD}
COPY --from=install /temp/dev/node_modules node_modules
COPY . .
ENV NODE_ENV=production
RUN bun run prepare
RUN bun run build

FROM base AS release
COPY --from=install /temp/prod/node_modules node_modules
COPY --from=prerelease /usr/src/app/build build
COPY --from=prerelease /usr/src/app/package.json .

USER bun
EXPOSE 5173/tcp
ENTRYPOINT [ "bun", "--smol", "run", "build/index.js" ]
```

## 환경 변수 설정

### .env 파일 사용

`docker-compose.yml`에서 환경 파일 참조:

```yaml
services:
  backend:
    env_file:
      - backend/.env
    build: ./backend
    # ...
```

`backend/.env`:

```bash
DATABASE_URL=sqlite:/app/data/sqlite.db?mode=rwc
ADMIN_ID=admin
ADMIN_PW=SecurePassword123!
RUST_LOG=backend=info,tower_http=info
```

### 보안 권장사항

!!! danger "프로덕션 보안"
    - 절대 기본 비밀번호(`admin123`)를 사용하지 마세요
    - `.env` 파일을 Git에 커밋하지 마세요
    - 강력한 비밀번호 사용 (20자 이상 권장)

```bash
# 강력한 비밀번호 생성
openssl rand -base64 32
```

## 데이터 영속성

### Volume 설정

데이터베이스 데이터를 유지하려면 볼륨 사용:

#### SQLite 사용 시
```yaml
services:
  backend:
    volumes:
      - ./backend/data:/app/data          # 호스트 디렉토리
      - backend_data:/app/data            # Docker 볼륨 (권장)
    # ...

volumes:
  backend_data:
```

#### PostgreSQL 사용 시 (예시)
```yaml
services:
  db:
    image: postgres:15-alpine
    environment:
      - POSTGRES_USER=codelab
      - POSTGRES_PASSWORD=secure_password
      - POSTGRES_DB=open_codelabs
    volumes:
      - postgres_data:/var/lib/postgresql/data

  backend:
    environment:
      - DATABASE_URL=postgres://codelab:secure_password@db:5432/open_codelabs
    depends_on:
      - db
    # ...

volumes:
  postgres_data:
```

### 백업 전략

#### 데이터베이스 백업

```bash
# SQLite 데이터베이스 백업
docker compose exec backend sqlite3 /app/data/sqlite.db ".backup /app/data/backup.db"

# 호스트로 복사
docker cp <container_id>:/app/data/backup.db ./backup.db
```

#### 자동 백업 스크립트

```bash
#!/bin/bash
# backup.sh

BACKUP_DIR="./backups"
TIMESTAMP=$(date +%Y%m%d_%H%M%S)

mkdir -p $BACKUP_DIR

# 데이터베이스 백업
docker compose exec -T backend sqlite3 /app/data/sqlite.db ".backup /app/data/backup_$TIMESTAMP.db"
docker cp $(docker compose ps -q backend):/app/data/backup_$TIMESTAMP.db $BACKUP_DIR/

echo "Backup created: $BACKUP_DIR/backup_$TIMESTAMP.db"

# 30일 이상 된 백업 삭제
find $BACKUP_DIR -name "backup_*.db" -mtime +30 -delete
```

```bash
# 실행 권한 부여
chmod +x backup.sh

# Cron으로 매일 자동 백업
0 2 * * * /path/to/backup.sh
```

## 리버스 프록시 설정

### Nginx를 사용한 프록시

`docker-compose.yml`에 nginx 추가:

```yaml
services:
  nginx:
    image: nginx:alpine
    ports:
      - "80:80"
      - "443:443"
    volumes:
      - ./nginx.conf:/etc/nginx/nginx.conf:ro
      - ./certs:/etc/nginx/certs:ro
    depends_on:
      - frontend
      - backend

  backend:
    # ports를 expose로 변경 (외부 노출 안 함)
    expose:
      - "8080"

  frontend:
    expose:
      - "5173"
```

`nginx.conf`:

```nginx
events {
    worker_connections 1024;
}

http {
    upstream frontend {
        server frontend:5173;
    }

    upstream backend {
        server backend:8080;
    }

    server {
        listen 80;
        server_name your-domain.com;

        # Frontend
        location / {
            proxy_pass http://frontend;
            proxy_set_header Host $host;
            proxy_set_header X-Real-IP $remote_addr;
            proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
            proxy_set_header X-Forwarded-Proto $scheme;
        }

        # Backend API
        location /api {
            proxy_pass http://backend;
            proxy_set_header Host $host;
            proxy_set_header X-Real-IP $remote_addr;
        }

        # WebSocket support
        location /api/ws {
            proxy_pass http://backend;
            proxy_http_version 1.1;
            proxy_set_header Upgrade $http_upgrade;
            proxy_set_header Connection "upgrade";
            proxy_set_header Host $host;
        }
    }
}
```

### HTTPS/SSL 설정

Let's Encrypt 사용:

```yaml
services:
  certbot:
    image: certbot/certbot
    volumes:
      - ./certs:/etc/letsencrypt
      - ./certbot-data:/var/www/certbot
    command: certonly --webroot --webroot-path=/var/www/certbot --email your@email.com --agree-tos --no-eff-email -d your-domain.com
```

HTTPS nginx 설정:

```nginx
server {
    listen 443 ssl;
    server_name your-domain.com;

    ssl_certificate /etc/nginx/certs/live/your-domain.com/fullchain.pem;
    ssl_certificate_key /etc/nginx/certs/live/your-domain.com/privkey.pem;

    # SSL 설정
    ssl_protocols TLSv1.2 TLSv1.3;
    ssl_ciphers HIGH:!aNULL:!MD5;

    # ... 나머지 설정
}

# HTTP를 HTTPS로 리다이렉트
server {
    listen 80;
    server_name your-domain.com;
    return 301 https://$server_name$request_uri;
}
```

## 프로덕션 최적화

### 리소스 제한

```yaml
services:
  backend:
    deploy:
      resources:
        limits:
          cpus: '1.0'
          memory: 512M
        reservations:
          cpus: '0.5'
          memory: 256M
```

### Health Checks

```yaml
services:
  backend:
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:8080/api/codelabs"]
      interval: 30s
      timeout: 10s
      retries: 3
      start_period: 40s

  frontend:
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:5173"]
      interval: 30s
      timeout: 10s
      retries: 3
```

### 자동 재시작

```yaml
services:
  backend:
    restart: unless-stopped

  frontend:
    restart: unless-stopped
```

## Docker Compose 명령어 참조

### 기본 명령어

```bash
# 빌드만
docker compose build

# 캐시 없이 빌드
docker compose build --no-cache

# 백그라운드 실행
docker compose up -d

# 특정 서비스만 실행
docker compose up backend

# 스케일링 (여러 인스턴스)
docker compose up --scale backend=3

# 중지
docker compose stop

# 재시작
docker compose restart

# 완전 삭제 (볼륨 포함)
docker compose down -v
```

### 로그 및 모니터링

```bash
# 모든 로그
docker compose logs

# 실시간 로그
docker compose logs -f

# 특정 서비스 로그
docker compose logs -f backend

# 최근 100줄만
docker compose logs --tail=100

# 타임스탬프 포함
docker compose logs -t
```

### 디버깅

```bash
# 컨테이너 접속
docker compose exec backend sh

# 명령 실행
docker compose exec backend ls /app/data

# 파일 복사 (컨테이너 → 호스트)
docker cp <container_id>:/app/data/sqlite.db ./

# 파일 복사 (호스트 → 컨테이너)
docker cp ./config.toml <container_id>:/app/
```

### 정리

```bash
# 중지된 컨테이너 제거
docker compose rm

# 사용하지 않는 이미지 제거
docker image prune

# 전체 시스템 정리
docker system prune -a
```

## 문제 해결

### 마이그레이션 오류 (Checksum Mismatch)

최근 업데이트로 PostgreSQL/MySQL 지원을 위해 마이그레이션 파일이 수정되었습니다. 기존 SQLite 사용자 중 `Error: migration ... was previously applied but has been modified` 에러가 발생하는 경우 다음 방법 중 하나를 시도하세요:

1. **데이터베이스 초기화 (권장)**: 기존 데이터를 보존할 필요가 없다면 SQLite 파일을 삭제하고 다시 시작합니다.
   ```bash
   rm backend/data/sqlite.db
   docker compose up --build
   ```
2. **PostgreSQL/MySQL로 전환**: 새로운 데이터베이스를 사용하는 경우 이 문제가 발생하지 않습니다. [환경 변수 가이드](environment.md)를 참조하여 `DATABASE_URL`을 설정하세요.

### 컨테이너가 계속 재시작됨

```bash
# 로그 확인
docker compose logs backend

# 수동으로 실행하여 에러 확인
docker compose run backend sh
```

### 포트 충돌

```bash
# 사용 중인 포트 확인
sudo lsof -i :8080

# docker-compose.yml에서 포트 변경
ports:
  - "8081:8080"  # 호스트:컨테이너
```

### 디스크 공간 부족

```bash
# Docker가 사용 중인 공간 확인
docker system df

# 정리
docker system prune -a --volumes
```

### 네트워크 문제

```bash
# 네트워크 재생성
docker compose down
docker network prune
docker compose up
```

## 다음 단계

- [로컬 개발 환경](local-development.md) - 개발 환경 구성
- [공개 배포](public-deployment.md) - ngrok/bore/cloudflare로 외부 공개
- [환경 변수](environment.md) - 상세 설정 가이드

## 참고 자료

- [Docker Compose 공식 문서](https://docs.docker.com/compose/)
- [Docker 보안 베스트 프랙티스](https://docs.docker.com/develop/security-best-practices/)
- [Multi-stage builds](https://docs.docker.com/develop/develop-images/multistage-build/)
