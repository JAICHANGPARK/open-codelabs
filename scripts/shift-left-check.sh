#!/usr/bin/env bash
set -euo pipefail

if [[ "${SKIP_SHIFT_LEFT:-0}" == "1" ]]; then
  echo "[shift-left] SKIP_SHIFT_LEFT=1 set; skipping checks." >&2
  exit 0
fi

MODE="${1:---full}"
REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

has_match() {
  local pattern="$1"
  local input="$2"
  [[ -n "$input" ]] && grep -qE "$pattern" <<<"$input"
}

run_backend_checks() {
  echo "[shift-left] Backend: cargo fmt --check"
  (cd backend && cargo fmt --check)
  echo "[shift-left] Backend: cargo clippy --all-targets"
  (cd backend && cargo clippy --all-targets)
  echo "[shift-left] Backend: cargo test --locked"
  (cd backend && cargo test --locked)
}

run_frontend_checks() {
  local include_build="$1"
  echo "[shift-left] Frontend: bun run check"
  (cd frontend && bun run check)
  echo "[shift-left] Frontend: bun test"
  (cd frontend && bun test)
  if [[ "$include_build" == "yes" ]]; then
    echo "[shift-left] Frontend: bun run build"
    (cd frontend && bun run build)
  fi
}

run_landing_checks() {
  local include_build="$1"
  echo "[shift-left] Landing: bun run check"
  (cd landing && bun run check)
  if [[ "$include_build" == "yes" ]]; then
    echo "[shift-left] Landing: bun run build"
    (cd landing && bun run build)
  fi
}

case "$MODE" in
  --staged)
    bash "$REPO_ROOT/scripts/check-secrets.sh" --staged

    staged_files="$(git diff --cached --name-only --diff-filter=ACMR)"
    if [[ -z "$staged_files" ]]; then
      echo "[shift-left] No staged files to check."
      exit 0
    fi

    staged_rs=()
    while IFS= read -r file; do
      if [[ "$file" == backend/*.rs && -f "$file" ]]; then
        staged_rs+=("$file")
      fi
    done <<<"$staged_files"

    if [[ "${#staged_rs[@]}" -gt 0 ]]; then
      echo "[shift-left] Backend: rustfmt --edition 2021 --check (${#staged_rs[@]} staged file(s))"
      rustfmt --edition 2021 --check "${staged_rs[@]}"
    fi

    if has_match '^frontend/' "$staged_files" && ! [[ "$(grep -E '^frontend/' <<<"$staged_files" | grep -vE '\.(md|txt)$' || true)" == "" ]]; then
      echo "[shift-left] Frontend: bun run check"
      (cd frontend && bun run check)
    fi

    if has_match '^landing/' "$staged_files" && ! [[ "$(grep -E '^landing/' <<<"$staged_files" | grep -vE '\.(md|txt)$' || true)" == "" ]]; then
      echo "[shift-left] Landing: bun run check"
      (cd landing && bun run check)
    fi

    echo "[shift-left] Staged checks passed."
    ;;

  --push)
    bash "$REPO_ROOT/scripts/check-secrets.sh" --all

    run_backend=0
    run_frontend=0
    run_landing=0

    if git rev-parse --abbrev-ref --symbolic-full-name '@{u}' >/dev/null 2>&1; then
      changed_files="$(git diff --name-only '@{u}...HEAD' || true)"
      if [[ -z "$changed_files" ]]; then
        echo "[shift-left] No outgoing commits vs upstream; nothing extra to verify."
        exit 0
      fi
      if has_match '^(backend/|scripts/|Cargo\.|\.github/)' "$changed_files"; then
        run_backend=1
      fi
      if has_match '^(frontend/|scripts/|\.github/)' "$changed_files"; then
        run_frontend=1
      fi
      if has_match '^(landing/|scripts/|\.github/)' "$changed_files"; then
        run_landing=1
      fi
    else
      run_backend=1
      run_frontend=1
      run_landing=1
    fi

    if [[ "$run_backend" -eq 1 ]]; then
      run_backend_checks
    fi
    if [[ "$run_frontend" -eq 1 ]]; then
      run_frontend_checks "no"
    fi
    if [[ "$run_landing" -eq 1 ]]; then
      run_landing_checks "no"
    fi

    echo "[shift-left] Push checks passed."
    ;;

  --full)
    bash "$REPO_ROOT/scripts/check-secrets.sh" --all
    run_backend_checks
    run_frontend_checks "yes"
    run_landing_checks "yes"
    echo "[shift-left] Full checks passed."
    ;;

  --security)
    bash "$REPO_ROOT/scripts/check-secrets.sh" --all

    echo "[shift-left] Backend security: cargo audit"
    if command -v cargo-audit >/dev/null 2>&1; then
      (cd backend && cargo audit)
    else
      echo "[shift-left] cargo-audit not installed (install via: cargo install cargo-audit)" >&2
    fi

    echo "[shift-left] Frontend security: bun audit --audit-level=high"
    (cd frontend && bun audit --audit-level=high) || echo "[shift-left] Frontend audit reported high/critical findings (review above)." >&2

    echo "[shift-left] Landing security: bun audit --audit-level=high"
    (cd landing && bun audit --audit-level=high) || echo "[shift-left] Landing audit reported high/critical findings (review above)." >&2
    ;;

  *)
    echo "Usage: $0 [--staged|--push|--full|--security]" >&2
    exit 2
    ;;
esac
