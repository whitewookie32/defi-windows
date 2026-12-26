# Defi for Windows

A Niri-inspired scrollable-tiling window manager for Windows 10 and 11, written in
Rust. It is a port of [Defi](LICENSE-ORIGINAL) for macOS by Quentin Eude (MIT):
the same columns, stacks, widths, scrolling rules, shortcuts and config file.

Windows are laid out as columns on a horizontal strip, one strip per workspace and
each monitor with its own stack of workspaces. A new window opens as a new column to
the right of the focused one. The strip scrolls so the focused column is always in
view; columns that scroll out of view wait at the edge of the screen, one pixel
showing, as in the original. Columns can hold a vertical stack of windows.

## Install

Download **Defi-Windows-0.2.0-x64-Setup.exe** from the [latest release](https://github.com/whitewookie32/defi-windows/releases/latest). See [installer details](installer/README.md) for installation behavior, verification limits and rebuilding instructions. A portable ZIP is also available.

## Build

Requirements: Windows 10/11, [Rust](https://rustup.rs) 1.99.1 or later with the MSVC
toolchain (`x86_64-pc-windows-msvc`, the default on Windows), and the Visual Studio
Build Tools "Desktop development with C++" workload for the linker.

```powershell
cargo build --release --target x86_64-pc-windows-msvc --workspace
```

This builds two programs in `target\x86_64-pc-windows-msvc\release\`: `defi.exe`, the
window manager, and `defi-settings.exe`, its settings window (drawn with
[Rune](https://github.com/anomalyco/rune), fetched by Cargo). Keep them in the same
folder. A release build has no console window; Defi lives in the notification area.

### Tests

The layout engine, config, key bindings, window classification and workspace logic
are plain Rust with no Windows calls, so their unit tests run on any OS:

```sh
cargo test
```

## Use

Run `defi.exe`. Windows already open are arranged left to right; the tray icon shows
the current workspace and column in its tooltip. Left-click it for the list of
windows on the focused desktop: pick one to scroll to it and focus it, or step with
**Next window**/**Previous window**. Right-click it for **Settings...**, **Pause**
(stop arranging, bring every window back on screen, and free the shortcuts),
**Reload config**, **Open config file**, **Shortcuts**, the log, or **Quit**.
Quitting also brings every off-screen window back.

The tray menu also offers **Float / Tile focused window** and **Always float
<App>** for the foreground app. **Always float <App>** is checked when that
executable is in `floating_apps`; choosing it adds or removes the app and updates
its open windows immediately.

A window that is alone on its desktop fills the screen (inside the gaps). When a
second automatic window opens, the two split the centered **Display Fill** strip
(`two_window_split`, default 50/50); a window you resized or set a width for keeps it,
and the other takes the space left. A third automatic window switches to a centered 3-column split
(`three_window_center`, default 20/60/20). By default (`layout.focus_to_largest =
true`), focusing a tiled window in a smaller section of an active 2-window asymmetric
or 3-window split swaps its column contents into the largest section while keeping
each section's slot width fixed; `mod` + `Tab` keeps a cycling snapshot so it visits
every window without ping-ponging, and `focus_follows_mouse` waits for pointer
movement after layout shifts. With four or more windows, the strip scrolls at normal
column widths. When windows close back down to three, two, or one, the remaining
windows expand automatically. Turn auto-splits and single-window fill off with **A
lone window fills the screen** in Settings (`[layout] fill_single_window`).

To start it with Windows, put a shortcut to `defi.exe` in `shell:startup`.

### Shortcuts

`mod` is **Ctrl+Alt** by default; `cmd` means the **Windows key**.

| Keys | Action |
| --- | --- |
| `mod` + `←`/`→` (or `H`/`L`) | Focus the column to the left/right (the strip scrolls) |
| `mod` + `↑`/`↓` (or `K`/`J`) | Focus the window above/below in the stack |
| `mod` + `Home`/`End` | Focus the first/last column |
| `mod` + `Win` + `←`/`→` | Move the column left/right |
| `mod` + `Win` + `↑`/`↓` | Move the window up/down in its stack |
| `mod` + `Win` + `Home`/`End` | Move the column to the start/end |
| `mod` + `-` / `=` (or `R`) | Previous/next preset width (33 %, 50 %, 66 %, 80 %) |
| `mod` + `F` | Maximize the column, or restore its width |
| `mod` + `C` | Center the column |
| `mod` + `;` / `'` | Join the window into the stack on the left/right |
| `mod` + `.` | Split the window out of its stack |
| `mod` + `[` / `]` | Join that side, or split out to that side |
| `mod` + `V` | Float or tile the window; `mod` + `Shift` + `V` selects floating windows |
| `mod` + `Shift` + `F` | Add or remove the focused app from `floating_apps` and update its open windows |
| `mod` + `I`/`U` (or `PgUp`/`PgDn`) | Workspace above/below |
| `mod` + `Win` + `I`/`U` | Move the column to the workspace above/below |
| `mod` + `1`…`9` | Workspace by name or position; with `Win`, move the column there |
| `mod` + `Shift` + arrows | Focus another monitor; with `Win`, move the column there |
| `mod` + `Shift` + `I`/`U` | Reorder the workspace |
| `mod` + `Tab` (or `N`) | Next window on this desktop, wrapping from the last to the first |
| `mod` + `Shift` + `Tab` (or `Shift` + `N`) | Previous window, wrapping from the first to the last |
| `mod` + `,` | Open Settings |
| `mod` + `Shift` + `/` | Show all shortcuts |

Cycling visits every window of the desktop, left to right and top to bottom in a
stack, then floating windows, and scrolls the chosen one into view. With the mouse,
hold `mod` (**Ctrl+Alt**) and turn the wheel over a monitor: down for the next
window, up for the previous one, on that monitor's desktop. The tray icon's
left-click window list is the other mouse route.

With the mouse, drag a window by its title bar onto another monitor and let go: it
joins that monitor's current workspace as a new column beside the focused one, and
focus follows it there. A window dropped on its own monitor snaps back to its tile.
A window dragged out of a stack leaves the rest of the stack in place.

Some chords may be taken by Windows or another program; Defi lists those in its log
and in a notification. Change `mod` or rebind keys in the config.

### Settings

**Settings...** in the tray menu (or `mod` + `,`) opens a settings window with the
common options, grouped in a sidebar: the modifier keys, layout and gaps,
single-window fill, monitor containment, mouse focus, wheel cycling, animation,
workspace names and custom shortcuts. **Save** (or `Ctrl` + `S`) checks the values
first and refuses anything Defi would reject, naming the field; then it writes only
the options you changed into the config file, keeping its comments and rules, and
Defi reloads it at once. **Revert** puts the form back. **Open config file** opens the
file itself for everything else, such as window rules.

The window is `defi-settings.exe`, beside `defi.exe`. If it is missing or cannot start
(no usable graphics driver, say), Defi opens its built-in native settings window
instead, with the same options. Set `DEFI_NATIVE_SETTINGS=1` to always use the native one.

#### Settings from scripts, test harnesses and AI agents

`defi-settings.exe` also works without a window, so a script, a test harness or a
remote agent (over SSH, say) can read and change the settings. Every setting has an id,
`section.key` as in the config file: `layout.gaps`, `input.cycle_wheel`, `mod`, `keys`.

```powershell
defi-settings --get                        # every setting as JSON: id, group, label, help, kind, options, value
defi-settings --set layout.gaps=12 --set animation.enabled=off
defi-settings --set "keys=mod-d = diagnostic-mark;mod-shift-p = toggle-pause"
defi-settings --config D:\test\config.toml --get
```

`--set` validates as **Save** does, writes only those settings, and prints the new
settings as JSON; on a bad id or value it prints `{"error": ...}`, changes nothing and
exits with 1. Toggles take `true`/`false`, `on`/`off`, `yes`/`no` or `1`/`0`; in `keys`,
`;` separates lines. `--config PATH` (or `DEFI_CONFIG`) picks the file; the default is
Defi's own. Defi reloads the file as soon as it changes.

The window itself can be driven headless too, with Rune's flags. Each control's key is
its setting's id; the sidebar's are `group-general`, `group-layout`, `group-mouse`,
`group-animation`, `group-workspaces`, `group-shortcuts` and `group-studio` (also
reachable via `--scene studio`); the buttons are `save`, `revert` and `open-file`.

```powershell
defi-settings --scene layout --snap layout.png     # render a group to a PNG
defi-settings --scene layout --tree tree.json      # the element tree, with every key and frame
defi-settings --script edit.json --snap after.png  # replay taps and typing, then render
```

```json
{"events": [
  {"t": 0.1, "type": "tap", "key": "group-layout"},
  {"t": 0.4, "type": "tap", "key": "layout.gaps"},
  {"t": 0.5, "type": "key", "name": "a", "cmd": true},
  {"t": 0.6, "type": "type", "text": "12"},
  {"t": 0.9, "type": "wheel", "key": "scroll", "dy": -600},
  {"t": 1.2, "type": "tap", "key": "layout.contain_to_monitor"},
  {"t": 1.5, "type": "tap", "key": "save"}
]}
```

`"cmd": true` is the primary modifier, Ctrl on Windows. A row below the fold needs the
`wheel` step first. `defi-settings --help` lists all of
this.

### Config

Defi reads `%APPDATA%\defi\config.toml` and reloads it when it changes; an invalid
file keeps the last valid configuration and shows the error in a notification. Saving
settings or toggling a floating app against a missing config writes a minimal
`config.toml` containing only the changed keys. **Open config file** seeds a missing
`config.toml` with the full commented `config.example.toml` (also bundled in the
install directory and printed by `defi --print-default-config`). Use another file
with `defi --config path\to\config.toml`, and validate one with `defi --check-config`.

```toml
mod = "ctrl+alt"

[input]
focus_follows_mouse = true
mouse_follows_focus = true

[layout]
gaps = 4
default_column_width = 0.80
preset_column_widths = [0.33, 0.50, 0.66, 0.80]
center_focused_column = "never"   # "always", "on-overflow"

[workspaces]
names = ["dev", "web", "dev-secondary", "tools"]
default = "dev"

[keys]
"mod-p" = "toggle-pause"

[[rules]]
app_id = "Code.exe"
workspace = "dev"
follow_focus = true

[[rules]]
title = "Picture-in-picture"
window = "force-floating"
```

The sections and command strings are the original's (see `CONFIGURATION.md` of
Defi). Windows specifics:

- `cmd` (also `win`) is the Windows key in accelerators and in `mod`.
- `app_id` matches the executable name, such as `Code.exe` or `code`; `role` matches
  the window class name, such as `ConsoleWindowClass`. Store and UWP apps all run in
  `ApplicationFrameHost.exe`, so match those by `title`.
- `[workspaces] monitors` takes 1-based monitor positions from left to right;
  `monitor_ids` and rule `monitor` take a display device name such as `DISPLAY2`.
- Gaps and reserved insets are logical pixels, scaled by each monitor's DPI.
- `[overview]`, `[decorations.borders]` and `[menu_bar]` are accepted and validated
  so a macOS config loads unchanged, but have no effect yet; scroll gestures are
  not ported.
- Additional commands: `toggle-pause`, `reload-config`, `quit`, and
  `cycle-windows next|previous`.
- `[input] cycle_wheel` (default `true`) and `cycle_wheel_modifier` (default
  `"mod"`; also `"alt"`, `"cmd"`, `"ctrl+shift"` and so on) set wheel cycling.
- `[layout] fill_single_window` (default `true`) lets a lone window fill the screen
  and enables automatic 2- and 3-window splits.
- `[layout] fill_percent` (`1`–`100`, default `100`), `two_window_split`
  (`0.25`–`0.75`, default `0.50`), and `three_window_center` (`0.40`–`0.70`, default
  `0.60`) set the global defaults for **Display Fill** and automatic splits.
- `[displays.<name>]` overrides `fill_percent`, `two_window_split`, and
  `three_window_center` for a single monitor (matched case-insensitively, ignoring a
  leading `\\.\`).
- `[[saved_layouts]]` stores named presets scoped to an exact normalized **Display
  Setup** (for example `setup = "DISPLAY1+DISPLAY2"` with `active = true` and
  `[saved_layouts.displays.<name>]` overrides). **Layout Studio** in `defi-settings`
  (`group-studio` / `--scene studio`) previews displays and manages these presets.
- `[rail]` configures the **Window Rail** overlay (`enabled`, default `true`; `edge`,
  `"left"` or `"right"`, default `"left"`). The resting edge notch reserves `0 px` in
  the tiling layout and expands on hover to list active, parked, floating, and
  minimized windows.
- Sleep, wake and docks: when a monitor goes away, its workspaces move to the
  primary monitor. When it comes back, they return to it with their windows, and it
  shows the workspace it was showing before. A monitor is recognised by its device
  name, or by the same position and size if Windows renumbered it. Defi waits 1.5 s
  for displays to settle after a wake or display change before rearranging. A
  workspace you move to another monitor yourself stays where you put it.
- `[layout] contain_to_monitor` (default `true`) keeps each monitor's windows on
  that monitor. A column partly scrolled out of view is trimmed at an edge shared
  with another monitor, and a parked window that would sit on a neighbour waits
  below every monitor instead. Set it to `false` for the original behaviour.
- `floating_apps` is a list of executable names that automatically float. It
  defaults to `Raycast.exe`, `Skry.exe`, `Scry.exe`, and `Taskmgr.exe`.
  `toggle-floating` (`mod` + `V`, `Ctrl+Alt+V` by default) toggles only the
  focused window for the current session; `toggle-float-app` (`mod` + `Shift` +
  `F`, `Ctrl+Alt+Shift+F`) adds or removes the focused app from the persistent
  list. The tray menu has the same focused-window and always-float actions.

### Which windows are tiled

Ordinary resizable application windows tile. Dialogs, windows owned by another
window, fixed-size and always-on-top windows float on their workspace. Tool
windows, menus, tooltips, splash screens, the taskbar and other shell surfaces are
left alone. Use `[[rules]] window = "force-tiled"` or `"force-floating"` when a
window is placed wrong. Shell and system security prompts such as `consent.exe`,
`smartscreen.exe`, and `credentialuibroker.exe` stay unmanaged. For other windows,
explicit `[[rules]]` take precedence over `floating_apps`; then matching apps float,
and remaining windows follow the automatic Win32 style check. A session toggle
overrides that per-window choice until the window is closed or toggled again.

Defi keeps Windows security prompts such as SmartScreen outside the tiled layout
and gives them priority as they open on the desktop. Foreground dialogs keep focus
when Defi rearranges windows or the pointer rests over a tile. Windows handles
elevation prompts on its secure desktop.

### Limits

- Windows of elevated (administrator) programs can only be moved when Defi itself
  runs as administrator.
- The original's display-staircase arrangement is not ported.
- Not ported yet: the Overview, window borders, the on-hold cheatsheet overlay
  (the tray's **Shortcuts** item and `mod-shift-slash` show the list instead),
  trackpad scroll gestures, and mouse drag reordering.

## Preview and self-test (any OS)

```sh
defi --screenshot shots/now.png   # draws a simulated desktop after 120 animated frames
defi --self-test shots/test.json  # drives shortcuts and reports each step
```

Both run the real layout engine on a simulated 1600 × 900 monitor, so they work on
macOS and Linux too.

## Project layout

| Path | What it holds |
| --- | --- |
| `src/layout/` | Columns, stacks, widths, frames and scroll targets (port of DefiCore) |
| `src/state/` | Monitors, workspaces, window lifecycle and every command |
| `src/config/`, `src/keys.rs`, `src/commands.rs` | Config file, validated atomic store (`src/config/store.rs`), shortcuts, command strings |
| `src/classify.rs`, `src/rail.rs`, `src/anim.rs` | Which windows tile, Window Rail model, spring motion |
| `src/settings.rs` | The settings window's options and how edits are written back |
| `src/platform/` | Windows only: event hooks, hotkeys, window placement, tray, native settings window |
| `settings-ui/` | `defi-settings.exe`: the Rune settings window and its `--get`/`--set` command line |
| `tests/` | Unit tests that run on any OS |
| `MECHANICS.md` | Every layout number and where it comes from |

## Licence

MIT. See `LICENSE`, which keeps the original copyright notice of Defi for macOS
(also in `LICENSE-ORIGINAL`), and `CREDITS.md`.
