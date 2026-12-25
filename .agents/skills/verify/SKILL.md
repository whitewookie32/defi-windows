---
name: verify
description: "Verify Defi for Windows (`defi` and `defi-settings`) by building the workspace, running doctor checks, driving the headless Rune Settings UI (`--script`, `--tree`, `--snap`), settings CLI (`--get`, `--set`), and `defi` simulation/config CLI (`--self-test`, `--screenshot`, `--check-config`) with an isolated config file. Use whenever proving UI, settings persistence, config validation, or layout/workspace changes in `defi-win`."
---

# Verify Defi for Windows

Drive the real compiled `defi` and `defi-settings` binaries against a disposable `config.toml` so verification never touches the user's own config or live desktop daemon.

## Launch

Build both binaries once from the repository root:

```sh
cargo build --workspace --locked
```

Set an isolated run directory and a separate surviving proof directory:

```sh
export RUN_ID="$(date +%s)-$$"
export VERIFY_TMP="/tmp/defi-verify-$RUN_ID"
export PROOF_DIR="/tmp/defi-verify-proof-$RUN_ID"
mkdir -p "$VERIFY_TMP" "$PROOF_DIR"
./target/debug/defi --print-default-config > "$VERIFY_TMP/config.toml"
```

There is no background server to keep running on macOS/Linux: each CLI and headless Rune window command starts, runs against `"$VERIFY_TMP/config.toml"`, and exits.

On Windows, **never** launch `defi.exe` when another `defi.exe` instance is already running (`Local\DefiScrollingTilingWindowManager` single-instance mutex); refuse to double-drive a user's live desktop session unless explicitly coordinating on a test host.

## Doctor

Run this read-only check before driving features or whenever anything looks off:

```sh
./target/debug/defi --version && \
./target/debug/defi --check-config --config "$VERIFY_TMP/config.toml" && \
./target/debug/defi-settings --config "$VERIFY_TMP/config.toml" --get >/dev/null
```

Expected: exit code `0`, `defi 0.1.0`, `valid (...)` printed by `--check-config`, and JSON settings schema returned by `defi-settings --get`.

## Drive

1. Read [features/README.md](features/README.md) first for preconditions, proof standards, and the feature index.
2. Drive the matching feature file:
   - [Settings UI](features/settings-ui.md) — drive the Rune `defi-settings` window headlessly with `--scene`, `--script`, `--tree`, and `--snap`, and confirm saved values from `--get` and `defi --check-config`.
   - [Settings CLI](features/settings-cli.md) — read and mutate settings via `defi-settings --get` / `--set` and verify error handling and TOML comment preservation.
   - [Layout self-test and preview](features/layout-self-test.md) — run `defi --self-test` and `defi --screenshot` to verify tiling, scrolling, stacking, floating, workspaces, and preview rendering.
   - [Config validation](features/config-validation.md) — run `defi --print-default-config` and `defi --check-config` across valid and invalid configs.

Prefer stable Rune keys (`group-layout`, `layout.gaps`, `layout.fill_single_window`, `save`, `revert`, `open-file`, `scroll`, `status-text`) rather than coordinates.

## Evidence

Store all proof artifacts under `"$PROOF_DIR/<feature>/"` (outside `"$VERIFY_TMP"` so cleanup never deletes them):

- **UI runs:** `--script` input JSON, `--tree` JSON (showing updated controls and `status-text`), `--snap` PNG screenshot, and a second read-only check via `defi-settings --config "$VERIFY_TMP/config.toml" --get` plus `defi --check-config --config "$VERIFY_TMP/config.toml"`.
- **CLI runs:** exact command, stdout, stderr, exit code, and resulting `config.toml` snippet when mutated.
- **Self-test / preview runs:** `--self-test` JSON report (all steps `passed: true`) and `--screenshot` PNG.
- **Stand-in boundary:** On macOS/Linux, `src/platform/` (`#[cfg(windows)]` WinEvent hooks, `RegisterHotKey`, `DeferWindowPos`, tray menu, native Win32 fallback settings) is not built or executed. Always label live Windows daemon checks as **unverified on this host** when running off Windows.

## Cleanup

Remove the scratch workspace `"$VERIFY_TMP"` after capturing proof; **never** remove `"$PROOF_DIR"`:

```sh
rm -rf "$VERIFY_TMP"
ls -la "$PROOF_DIR"
```

Do not kill processes by name; every headless `defi` and `defi-settings` invocation exits on completion.
