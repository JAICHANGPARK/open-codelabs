#!/usr/bin/env bash
set -euo pipefail

MODE="staged"
if [[ "${1:-}" == "--all" ]]; then
  MODE="all"
elif [[ "${1:-}" == "--staged" || -z "${1:-}" ]]; then
  MODE="staged"
else
  echo "Usage: $0 [--staged|--all]" >&2
  exit 2
fi

REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

FORBIDDEN_FILE_REGEX='(^|/)(\.env(\..+)?|[^/]+\.pem|[^/]+\.key|id_rsa|id_ed25519|.*credentials.*\.json|.*service-account.*\.json)$'
ALLOWED_ENV_REGEX='(^|/).*\.env\.(sample|example|template)$'

SECRET_PATTERN_LABELS=(
  "private-key"
  "google-api-key"
  "github-token"
  "aws-access-key"
  "openai-or-stripe-key"
)
SECRET_PATTERNS=(
  '-----BEGIN (RSA |EC |DSA |OPENSSH |PGP )?PRIVATE KEY-----'
  'AIza[0-9A-Za-z_-]{35}'
  '(gh[pousr]_[A-Za-z0-9_]{36,}|github_pat_[A-Za-z0-9_]{22,})'
  'AKIA[0-9A-Z]{16}'
  '(sk-[A-Za-z0-9]{20,}|sk_live_[A-Za-z0-9]{16,})'
)

EXCLUDED_PATHSPECS=(
  ':(exclude)frontend/bun.lock'
  ':(exclude)landing/bun.lock'
  ':(exclude)backend/Cargo.lock'
  ':(exclude)frontend/package-lock.json'
  ':(exclude)knowledge/**'
  ':(exclude)paper/**'
  ':(exclude)assets/**'
  ':(exclude)*.png'
  ':(exclude)*.jpg'
  ':(exclude)*.jpeg'
  ':(exclude)*.webp'
  ':(exclude)*.gif'
  ':(exclude)*.ico'
  ':(exclude)*.pdf'
  ':(exclude)*.woff'
  ':(exclude)*.woff2'
  ':(exclude)*.ttf'
  ':(exclude)*.zip'
  ':(exclude)*.tar.gz'
)

errors=0

check_forbidden_files() {
  local file
  while IFS= read -r file; do
    [[ -z "$file" ]] && continue
    if [[ "$file" =~ $ALLOWED_ENV_REGEX ]]; then
      continue
    fi
    if [[ "$file" =~ $FORBIDDEN_FILE_REGEX ]]; then
      echo "[secret-scan] Forbidden secret file detected: $file" >&2
      errors=$((errors + 1))
    fi
  done
}

if [[ "$MODE" == "staged" ]]; then
  staged_files="$(git diff --cached --name-only --diff-filter=ACMR)"
  if [[ -n "$staged_files" ]]; then
    check_forbidden_files <<<"$staged_files"
  fi

  added_lines="$(git diff --cached -U0 --diff-filter=ACMR -- . "${EXCLUDED_PATHSPECS[@]}" \
    | awk '
      /^\+\+\+ b\// { file = substr($0, 7); next }
      /^\+[^+]/ { print file ":" substr($0, 2) }
    ' || true)"

  if [[ -n "$added_lines" ]]; then
    for i in "${!SECRET_PATTERNS[@]}"; do
      label="${SECRET_PATTERN_LABELS[$i]}"
      pattern="${SECRET_PATTERNS[$i]}"
      matches="$(grep -E -e "$pattern" <<<"$added_lines" | grep -v 'shift-left:allow-secret' || true)"
      if [[ -n "$matches" ]]; then
        echo "[secret-scan] Potential secret ($label) in staged diff:" >&2
        echo "$matches" | cut -d: -f1 | sort -u | sed 's/^/  - /' >&2
        errors=$((errors + 1))
      fi
    done
  fi
else
  tracked_files="$(git ls-files)"
  if [[ -n "$tracked_files" ]]; then
    check_forbidden_files <<<"$tracked_files"
  fi

  for i in "${!SECRET_PATTERNS[@]}"; do
    label="${SECRET_PATTERN_LABELS[$i]}"
    pattern="${SECRET_PATTERNS[$i]}"
    matches="$(git grep -n -I -E -e "$pattern" -- . "${EXCLUDED_PATHSPECS[@]}" 2>/dev/null \
      | grep -v 'shift-left:allow-secret' || true)"
    if [[ -n "$matches" ]]; then
      echo "[secret-scan] Potential secret ($label) in tracked files:" >&2
      echo "$matches" | cut -d: -f1-2 | sed 's/^/  - /' >&2
      errors=$((errors + 1))
    fi
  done
fi

if [[ "$errors" -gt 0 ]]; then
  echo "[secret-scan] FAILED ($errors finding group(s)). Remove secrets or add 'shift-left:allow-secret' on intentional fake fixtures." >&2
  exit 1
fi

echo "[secret-scan] OK ($MODE)"
