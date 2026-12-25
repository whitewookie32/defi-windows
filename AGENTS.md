# Defi for Windows — Agent Guide

- Layout math & invariants: `MECHANICS.md`
- Project verification driver (Settings UI, CLI, `--self-test`): `.agents/skills/verify/SKILL.md`
- Cross-OS checks: `cargo test --workspace --locked` and `cargo clippy --workspace --all-targets --locked -D warnings`
- Windows cross-check on macOS (when `x86_64-pc-windows-gnu` stdlib + MinGW linker are available): `cargo check --target x86_64-pc-windows-gnu --locked --bin defi`

## Agent skills

### Issue tracker

GitHub Issues on `whitewookie32/defi-windows` (with local mirrors in `.scratch/` when used). See `docs/agents/issue-tracker.md`.

### Triage labels

Five canonical roles (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context (`GLOSSARY.md` and `docs/adr/` at repo root). See `docs/agents/domain.md`.
