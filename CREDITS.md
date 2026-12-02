# Credits

Defi for Windows is a Rust port of **Defi**, the Niri-inspired scrollable-tiling
window manager for macOS by Quentin Eude, released under the MIT License
(`LICENSE-ORIGINAL`). The layout rules, defaults, command names, key bindings and
config format follow the original's Swift source; no Swift code is included.

## Assets

None of the original's files are bundled: no pictures, icons, sounds or code. The
tray icon is drawn in code (`icon_pixels` in `src/preview.rs`), three overlapping
columns on a dark tile after the idea of the original's icon. `LICENSE-ORIGINAL`
reproduces the original's MIT notice, which the licence requires to be kept, and
`config.example.toml` is a new example with the same settings, using Windows
executable names.

## What the behaviour follows

The rules were rewritten in Rust after the original's Swift modules: DefiCore
(columns, stacks, widths, frames, gaps, scroll targets, centering, stack heights,
parking), DefiConfig (defaults, validation, built-in shortcuts, accelerators),
DefiModel (command strings), DefiRuntime (gap mapping, workspace lifecycle), and
its `CONFIGURATION.md` and `CONTEXT.md` documents. `MECHANICS.md` names the module
behind each number.

## Libraries

`windows` (Microsoft, MIT/Apache-2.0), `serde`, `serde_json`, `toml`, `regex`, `png`
(MIT/Apache-2.0).
