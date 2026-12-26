# Settings UI

The Settings window (`defi-settings`) lets a user browse option groups in the sidebar, change toggles, choices, and text fields, see validation errors inline, revert edits, and save changed options back into `config.toml`.

## Sub-features

- `settings-ui-navigate` switches sidebar groups (`group-general`, `group-layout`, `group-mouse`, `group-animation`, `group-workspaces`, `group-shortcuts`).
- `settings-ui-edit-save` modifies controls (`layout.gaps`, `layout.fill_single_window`), saves with `save`, and writes only changed keys to `config.toml`.
- `settings-ui-invalid` rejects invalid input on `save` without modifying `config.toml` and displays an error in `status-text`.
- `settings-ui-revert` discards unsaved edits with `revert`.

## How to get to it (user POV)

- Open **Settings...** from the Defi tray menu or press `mod + ,` on Windows, or run `defi-settings --config <path>`.
- Headless verification drives the same Rune app via `defi-settings --config <path> --scene <group> --script <in.json> --tree <out.json> --snap <out.png>`.

## Driving it with defi-settings

Preconditions:

- `./target/debug/defi-settings` is built and Doctor passes.
- `"$VERIFY_TMP/config.toml"` exists with default `layout.gaps = 8` and `layout.fill_single_window = true`.
- `mkdir -p "$PROOF_DIR/settings-ui"`.

- **Navigate and render baseline.** Open the Layout group cleanly. Run `./target/debug/defi-settings --config "$VERIFY_TMP/config.toml" --scene layout --tree "$PROOF_DIR/settings-ui/before.tree.json" --snap "$PROOF_DIR/settings-ui/before.png"`. Exit code is `0`; the PNG renders the `Layout` heading and `before.tree.json` includes `layout.gaps` and `layout.fill_single_window`.
- **Edit and save.** Write `"$VERIFY_TMP/edit-save.json"` to navigate to `group-layout`, select `layout.gaps`, select all (`"key": "a", "cmd": true`), type `"12"`, toggle `layout.fill_single_window`, and tap `save`:
  ```json
  {"events": [
    {"t": 0.1, "type": "tap", "key": "group-layout"},
    {"t": 0.25, "type": "tap", "key": "layout.fill_single_window"},
    {"t": 0.4, "type": "wheel", "key": "scroll", "dy": -500},
    {"t": 0.6, "type": "tap", "key": "layout.gaps"},
    {"t": 0.7, "type": "key", "name": "a", "cmd": true},
    {"t": 0.8, "type": "type", "text": "12"},
    {"t": 1.0, "type": "tap", "key": "save"}
  ]}
  ```
  Run `./target/debug/defi-settings --config "$VERIFY_TMP/config.toml" --script "$VERIFY_TMP/edit-save.json" --tree "$PROOF_DIR/settings-ui/after-save.tree.json" --snap "$PROOF_DIR/settings-ui/after-save.png"`. Exit code is `0`; `after-save.tree.json` shows `Saved. Defi reloads the file on its own.` in `status-text`.
- **Confirm persistence from a second view.** Run `./target/debug/defi-settings --config "$VERIFY_TMP/config.toml" --get > "$PROOF_DIR/settings-ui/after-save.get.json"` and `./target/debug/defi --check-config --config "$VERIFY_TMP/config.toml"`. Both succeed; `layout.gaps` is `"12"` and `layout.fill_single_window` is `"false"`.
- **Invalid value rejection.** Write `"$VERIFY_TMP/invalid.json"` to navigate to `group-layout`, scroll (`{"t": 0.25, "type": "wheel", "key": "scroll", "dy": -500}`), set `layout.gaps` to `"wide"`, and tap `save`, then run `./target/debug/defi-settings --config "$VERIFY_TMP/config.toml" --script "$VERIFY_TMP/invalid.json" --tree "$PROOF_DIR/settings-ui/invalid.tree.json" --snap "$PROOF_DIR/settings-ui/invalid.png"`. `invalid.tree.json` shows a `Gap between windows (px): "wide" is not a number` status and `defi-settings --get` still shows `layout.gaps` as `"12"`.
- **Revert draft.** Write `"$VERIFY_TMP/revert.json"` to type `"24"` into `layout.gaps` and tap `revert`, then check `defi-settings --get`: `layout.gaps` remains `"12"`.

## Gotchas

- Controls below the fold inside `scroll` require a `{"type": "wheel", "key": "scroll", "dy": -600}` event before tapping.
- Always pass `--config "$VERIFY_TMP/config.toml"`; omitting it reads/writes the user's real config file.
- `cmd: true` maps to Command on macOS and Ctrl on Windows.
- The native Win32 fallback settings window (`DEFI_NATIVE_SETTINGS=1`) exists only on Windows and is not covered by this Rune harness.
