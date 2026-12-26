# Layout self-test and preview

`defi --self-test` and `defi --screenshot` drive the real layout, state, animation, and preview engine on a simulated 1600x900 desktop so core tiling, stacking, floating, scrolling, and workspace behavior can be proven on any OS.

## Sub-features

- `layout-self-test` drives opening, moving/scrolling, resizing/stacking/maximize/floating, workspace switching, HUD rendering, and example config parsing.
- `layout-screenshot` renders the 5-window demo scene (after 120 animated frames) into a PNG image.

## How to get to it (user POV)

- Run `defi --self-test <file.json>` in a terminal.
- Run `defi --screenshot <file.png> [--config <path>]` in a terminal.

## Driving it with defi

Preconditions:

- `./target/debug/defi` is built and Doctor passes.
- `mkdir -p "$PROOF_DIR/layout-self-test"`.

- **Run simulated desktop suite.** Run `./target/debug/defi --self-test "$PROOF_DIR/layout-self-test/report.json"`. Exit code is `0`; JSON has `"version": 1` and 6 steps (`open`, `move`, `act`, `workspaces`, `hud`, `config`), each with `"passed": true`.
- **Render desktop preview.** Run `./target/debug/defi --config "$VERIFY_TMP/config.toml" --screenshot "$PROOF_DIR/layout-self-test/desktop.png"`. Exit code is `0`; stdout prints `saved ... after 240 frames` (or total drawn frames), and `desktop.png` is non-empty.

## Gotchas

- `--self-test` uses `Config::default()` internally and ignores `--config`; pass `--config` to `--screenshot` when testing config-dependent layout options like `gaps` or `default_column_width`.
- Neither `--self-test` nor `--screenshot` exercises Win32 window hooks, DPI scaling APIs, or real Windows Z-order; label live Windows behavior separately.
