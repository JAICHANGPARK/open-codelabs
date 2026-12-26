#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

chmod +x .githooks/pre-commit .githooks/pre-push scripts/check-secrets.sh scripts/shift-left-check.sh scripts/install-hooks.sh
git config core.hooksPath .githooks

echo "Installed Git hooks (core.hooksPath=.githooks)."
echo "  - pre-commit: scripts/shift-left-check.sh --staged"
echo "  - pre-push:   scripts/shift-left-check.sh --push"
echo "Emergency bypass: SKIP_SHIFT_LEFT=1 git commit|push ..."
