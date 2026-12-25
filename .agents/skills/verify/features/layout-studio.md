# Layout Studio

The **Layout Studio** page inside `defi-settings` visualizes connected displays (or deterministic simulated laptop and external monitors off Windows and under `--scene studio`), previews **Display Fill** and automatic 2- and 3-window splits, and manages **Saved Layouts** scoped by **Display Setup** directly in `config.toml`.

## Sub-features

- `layout-studio-scene` opens **Layout Studio** via sidebar tab `group-studio` or headless `--scene studio` showing deterministic Laptop (`1920×1200 · 125%`) and External (`2560×1440 · 100%`) display cards.
- `layout-studio-preview-adjust` selects a monitor (`studio-display-0`, `studio-display-1`), toggles 2- and 3-window previews (`studio-preview-2`, `studio-preview-3`), and adjusts **Display Fill** (`studio-fill-minus`, `studio-fill-plus`, `studio-fill-input`), **Two-window split** (`studio-split2-minus`, `studio-split2-plus`, `studio-split2-equal`), and **Three-window center** (`studio-split3-minus`, `studio-split3-plus`, `studio-split3-default`).
- `layout-studio-saved-layouts` saves named **Saved Layouts** (`studio-layout-name`, `studio-save-layout`) and switches active presets (`studio-layout-0`, `studio-layout-1`, ...) for the current **Display Setup**.
- `layout-studio-dock-scope` switches between `Docked` (`DISPLAY1+DISPLAY2`) and `Laptop only` (`DISPLAY1`) using `studio-dock-toggle` without overwriting the other setup's presets.

## How to get to it (user POV)

- Open **Defi Settings** and select **Layout Studio** in the sidebar (`group-studio`).
- Headless verification drives the deterministic simulated displays via `defi-settings --config <path> --scene studio --script <in.json> --tree <out.json> --snap <out.png>`.

## Driving it with defi-settings

Preconditions:

- `./target/debug/defi` and `./target/debug/defi-settings` are built and Doctor passes.
- `"$VERIFY_TMP/config.toml"` exists (for example from `./target/debug/defi --print-default-config`).
- `mkdir -p "$PROOF_DIR/layout-studio"`.

- **Render baseline Studio scene.** Run `./target/debug/defi-settings --config "$VERIFY_TMP/config.toml" --scene studio --tree "$PROOF_DIR/layout-studio/before.tree.json" --snap "$PROOF_DIR/layout-studio/before.png"`. Exit code is `0`; the PNG renders both simulated monitors with `20% / 60% / 20%` preview tiles and `before.tree.json` contains `group-studio`, `studio-dock-toggle`, `studio-display-0`, `studio-display-1`, `studio-fill-input`, `studio-layout-name`, and `studio-save-layout`.
- **Adjust, save named layout, and verify dock/undock scoping.** Write `"$VERIFY_TMP/studio-flow.json"`:
  ```json
  {"events": [
    {"t": 0.1, "type": "tap", "key": "studio-display-1"},
    {"t": 0.2, "type": "tap", "key": "studio-fill-minus"},
    {"t": 0.3, "type": "tap", "key": "studio-fill-minus"},
    {"t": 0.4, "type": "tap", "key": "studio-split3-default"},
    {"t": 0.5, "type": "tap", "key": "studio-layout-name"},
    {"t": 0.6, "type": "type", "text": "Focus 20-60-20"},
    {"t": 1.25, "type": "tap", "key": "studio-save-layout"},
    {"t": 1.45, "type": "tap", "key": "studio-dock-toggle"},
    {"t": 1.65, "type": "tap", "key": "studio-dock-toggle"}
  ]}
  ```
  Run `./target/debug/defi-settings --config "$VERIFY_TMP/config.toml" --scene studio --script "$VERIFY_TMP/studio-flow.json" --tree "$PROOF_DIR/layout-studio/after-flow.tree.json" --snap "$PROOF_DIR/layout-studio/after-flow.png"`. Exit code is `0`; `after-flow.tree.json` shows `DISPLAY1+DISPLAY2` restored with `studio-layout-0` (`Focus 20-60-20`) active, `DISPLAY2` at `90%` fill, and `20% / 60% / 20%` tiles.
- **Confirm persistence from a second view.** Run `./target/debug/defi --check-config --config "$VERIFY_TMP/config.toml"` and `./target/debug/defi-settings --config "$VERIFY_TMP/config.toml" --get > "$PROOF_DIR/layout-studio/after-flow.get.json"`, and inspect `"$VERIFY_TMP/config.toml"` for `[[saved_layouts]]` with `name = "Focus 20-60-20"`, `setup = "DISPLAY1+DISPLAY2"`, `active = true`, and `fill_percent = 90` under `DISPLAY2`.

## Gotchas

- Off Windows and whenever `--scene studio` is passed, simulated displays (`DISPLAY1` laptop `1920×1200 @ 125%`, `DISPLAY2` external `2560×1440 @ 100%`) are always shown so proofs are deterministic.
- Live Windows monitor enumeration (`defi::platform::monitors()`) only runs on Windows outside `--scene studio` and is **unverified on this host** when running off Windows.
- Always pass `--config "$VERIFY_TMP/config.toml"` so verification never edits the user's real config.
- Controls below the fold inside `scroll` (if the window is resized below `880×620`) require a `{"type": "wheel", "key": "scroll", "dy": -600}` event before tapping.
