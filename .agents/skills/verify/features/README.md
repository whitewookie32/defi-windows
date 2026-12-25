# Defi for Windows verification map

This directory is the maintained source for verifying user-facing behavior of `defi` and `defi-settings`. Read this index before driving the app, then follow the matching feature file.

## Baseline preconditions

- Build `./target/debug/defi` and `./target/debug/defi-settings` with `cargo build --workspace --locked`.
- Isolate every run with a dedicated `RUN_ID`, scratch directory `VERIFY_TMP="/tmp/defi-verify-$RUN_ID"`, and proof directory `PROOF_DIR="/tmp/defi-verify-proof-$RUN_ID"`.
- Seed `"$VERIFY_TMP/config.toml"` from `./target/debug/defi --print-default-config` (or an explicit empty file when testing defaults from scratch).
- Always pass `--config "$VERIFY_TMP/config.toml"` (or set `DEFI_CONFIG="$VERIFY_TMP/config.toml"`) so the user's real config is never read or modified.
- Run the Doctor check from `SKILL.md` before driving a feature.

## Driving conventions

- Treat every command and Rune key as literal.
- In `defi-settings --script`, target controls by their stable element keys (`group-general`, `group-layout`, `group-mouse`, `group-animation`, `group-workspaces`, `group-shortcuts`, `group-studio`, `<section>.<key>`, `studio-*`, `save`, `revert`, `open-file`, `scroll`), not pixel coordinates.
- Confirm any config mutation through a second read-only view (`defi-settings --get` and `defi --check-config`).
- Do not delete `"$PROOF_DIR"` during cleanup.

## Proof and skip reporting

- Capture both the user action (script/command) and resulting state (tree JSON, screenshot PNG, `--get` JSON, exit code).
- Record the feature ID and entry point used with each artifact.
- Report an unreachable path (for example, live Windows WinEvent/tray behavior when running on macOS/Linux) honestly as unverified on this host rather than substituting unit tests.

## Feature entry contract

Each feature file starts with an H1 title and one summary paragraph, followed by four H2 sections in order: `Sub-features`, `How to get to it (user POV)`, `Driving it with <harness>`, and `Gotchas`.

## Features

- [Settings UI](./settings-ui.md) covers headless Rune navigation, editing, validation errors, revert, and saving `config.toml`.
- [Layout Studio](./layout-studio.md) covers the visual display preview, Display Fill and split controls, dock/undock scoping, and Saved Layouts.
- [Settings CLI](./settings-cli.md) covers `--get`, `--set`, error reporting, and TOML comment/rule preservation.
- [Layout self-test and preview](./layout-self-test.md) covers `--self-test` and `--screenshot` against the simulated 1600x900 desktop.
- [Config validation](./config-validation.md) covers `--print-default-config` and `--check-config` for valid and invalid TOML inputs.
