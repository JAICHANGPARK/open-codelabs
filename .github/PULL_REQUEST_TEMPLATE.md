## Summary
<!-- Briefly describe what changed and why. -->

## Scope & Risk
- **Areas touched:** backend / frontend / landing / docs / CI
- **Risk & rollback notes:**

## Shift-Left Verification Checklist
- [ ] Ran `bash scripts/shift-left-check.sh --full` (or noted targeted checks below)
- [ ] Backend: `cargo fmt --check`, `cargo clippy --all-targets`, `cargo test --locked`
- [ ] Frontend: `bun run check`, `bun test`, `bun run build`
- [ ] Landing: `bun run check`, `bun run build`
- [ ] Confirmed no real API keys, `.env`, or secrets are included (`bash scripts/check-secrets.sh --all`)
- [ ] Added screenshots for UI changes (if applicable)

## Related Issues
<!-- e.g., Closes #123 -->
