# Mechanics sheet

Every number and rule that shapes how Defi for Windows arranges windows, with where it
comes from.

**About sources.** The original was supplied as Swift source code with no compiled
program: Craft Anything's triage reports "a folder", and its decompiler refuses it
("A folder is not native machine code", evidence
`ev_e71c746b1a1b8e384757d3572c4fd924834974a41f7101e369b828de5429f064`). So there are no
function addresses. Each value instead cites the exact function and `file:line` in
`source/Defi/Sources/`. That is a stronger authority than decompiled pseudocode, and
each value is cross-checked against a second place: the documentation
(`CONFIGURATION.md`) or a second function. Values marked **estimated** are
Windows-specific choices with no counterpart in the original, and were looked for
there first.

## Layout

| Value | Number / rule | Source | Cross-check |
| --- | --- | --- | --- |
| New column width | 0.80 of the strip | `LayoutConfig.init`, DefiConfig/ConfigModels.swift:253 | CONFIGURATION.md "Built-in defaults" |
| Preset column widths, wrapping | 0.33, 0.50, 0.66, 0.80 | ConfigModels.swift:254; `cycleWidth`, DefiCore/Workspace.swift:179 | CONFIGURATION.md `[layout]` |
| Preset stacked heights | 0.33, 0.50, 0.66 | ConfigModels.swift:255 | CONFIGURATION.md `[layout]` |
| Gap setting | 8 logical px (0–256) | ConfigModels.swift:258; validation Config.swift:154 | CONFIGURATION.md |
| Gap between windows | `gaps / 2` each side | RuntimeState.swift:944 | `horizontalGaps` = 2 × inner, Layout.swift |
| Gap at screen edges | `gaps`, or per-edge override | RuntimeState.swift:946–949 | CONFIGURATION.md table |
| Strip | viewport − outer gaps + one inner gap each side | `stripViewport`, DefiCore/Layout.swift:141 | "fractions that add up to 1 fill the monitor", CONFIGURATION.md |
| Window frame | slot inset by gaps, each gap at most (side − 1)/2 | `applyGaps`, Layout.swift:326 | `computeLayout`, Layout.swift:4 |
| New window position | after the focused column, focused | `insertNewWindow`, Workspace.swift:18 | CONTEXT.md "Column" |
| Scroll "never" | just enough to reveal: clamp(offset, right − 1, left) | `focusedColumnScrollTarget`, WorkspaceScrolling.swift:42 | CONFIGURATION.md "Focused column centering" |
| Overflow test (`on-overflow`) | span of both columns > 1 + 1e-9 strip widths | WorkspaceScrolling.swift:93 | CONFIGURATION.md "an exact fit counts" |
| Column wider than screen | left-aligned in every mode | WorkspaceScrolling.swift (`exactCenter`) | CONFIGURATION.md |
| `center-visible-columns` | centre the fully visible group | `visibleColumnsCenteredOffset`, WorkspaceScrolling.swift:180 | CONFIGURATION.md |
| `expand-column-to-available-width` | free space beside visible columns | `focusedColumnAvailableWidth`, WorkspaceScrolling.swift:149 | CONFIGURATION.md |
| `set-column-width` range | 0.05 – 1.0 of the strip | `setWidth`, Workspace.swift:290 | CONFIGURATION.md "at least 5%" |
| Maximize | toggles to 1.0, restores previous | `maximizeColumn`, Workspace.swift:322 | CONFIGURATION.md |
| Parked when showing ≤ | 1 px | `parkedSliverWidth`, DefiCore/Types.swift:3 | ContinuousStrip.swift |
| Parked sliver kept on screen | 1 px at the nearest side edge | `parkedFrame`, DefiCore/Parking.swift:15 | CONTEXT.md "Parking" |
| Parking vertical slack | 60 px | Parking.swift:4 | used in `parkedFrame` overlap probe |
| Title bar kept above work-area bottom | 32 px | Parking.swift:22 | — |
| Display Fill | `1`–`100%` (default `100%`); centered strip when not bypassed | **estimated** (Windows-specific) | `FILL_PERCENT_RANGE`, `src/config/mod.rs` |
| Display Fill bypass | empty workspace or lone single window with `fill_single_window = true` | **estimated** (Windows-specific) | `strip_for_columns`, `src/layout/frames.rs` |
| Display Fill minimum usable width | `min(full.width, 80 × clamp(column_count, 1, 3))` | **estimated** (Windows-specific) | `centered_strip`, `src/layout/frames.rs` |
| 2-window auto-split | `0.25`–`0.75` (default `0.50`) for first automatic column; second gets remainder | **estimated** (Windows-specific) | `TWO_WINDOW_SPLIT_RANGE`, `src/config/mod.rs` |
| 3-window auto-split | center `0.40`–`0.70` (default `0.60`); each side `(1 − center) / 2` | **estimated** (Windows-specific) | `THREE_WINDOW_CENTER_RANGE`, `src/config/mod.rs` |
| Focus to largest section | `layout.focus_to_largest = true`; when `fill_single_window` is active and a 2- or 3-column shared layout has one strictly largest slot (`max > second + 1 px`), focusing a smaller slot swaps column contents (`windows`, `focused_window`, `window_heights`) into it while keeping slot widths fixed | **estimated** (Windows-specific) | `promote_focused_to_largest`, `src/layout/mod.rs` |
| Cycle snapshot & hover guard | consecutive `CycleWindows` reuse the starting `desktop_windows` snapshot (when unchanged) to avoid ping-ponging; Windows `focus_follows_mouse` suppresses focus switches after target-layout shifts until the pointer moves `> 2 px` | **estimated** (Windows-specific) | `cycle_windows`, `src/state/commands.rs`; `pointer_focus`, `src/platform/mod.rs` |
| Window Rail notch | `6 × 96` logical px, reserves `0 px` in layout | **estimated** (Windows-specific) | `src/rail.rs` |
| Window Rail expanded overlay | `180` logical px wide, `32` px row height, `10` px gap before minimized section | **estimated** (Windows-specific) | `src/rail.rs` |

## Stacks

| Value | Number / rule | Source | Cross-check |
| --- | --- | --- | --- |
| Smallest share of a stacked window | 0.05 | `minimumStackWindowShare`, StackConstraints.swift:111 | CONFIGURATION.md "at least 5%" |
| Largest share | 1 − 0.05 × (n − 1) | `clampedStackWindowShare`, StackConstraints.swift:183 | — |
| Height command | target share; others keep 0.05 and split the rest by their excess over 0.05 | `stackShares`, StackConstraints.swift:154 | `setFocusedWindowHeight`, CommandReducer.swift:532 |
| Dragging a stack edge | only the neighbour across that edge absorbs | `stackShares(absorber:)`, StackConstraints.swift:162 | CONFIGURATION.md "Stacks" |
| Pixel height | (height + its top + bottom gaps) / column height | `stackWindowShare`, StackConstraints.swift:143; `stackVerticalGaps`:234 | — |
| Preset height step | next reachable preset; match within 0.005; else smallest above | CommandReducer.swift:567–582 | CONFIGURATION.md "wrapping after the last" |

## Native resize (user drags a window edge)

| Value | Number / rule | Source |
| --- | --- | --- |
| New column width | max(slot + actual − target, 80) px | `tiledWindowWidthLearning`, ScrollReconciliation.swift:297 |
| Applied only when it moves the slot by | ≥ 1 px | ScrollReconciliation.swift:298 |
| Ignored when | workspace inactive, column maximized, window `intrinsic_size` | ScrollReconciliation.swift:244, 257–258 |

## Motion

| Value | Number / rule | Source |
| --- | --- | --- |
| Spring stiffness | 800 (100–2000) | ConfigModels.swift:184; Config.swift:173 |
| Damping ratio | 0.9 (0.5–1) | ConfigModels.swift:184; Config.swift:176 |
| Spring | unit mass, ω = √k, damping 2ζω, closed form | `AnimationConfig.omega/remaining/rate`, RibbonProxyRenderer.swift:1819–1837; `ribbonProxySpringAnimation`:1841 |
| Visual stop | last 1/240 s sample with ≥ 2 px left, at least 0.12 s | `ribbonProxyVisualStop`, RibbonProxyRenderer.swift:1854–1858 |
| Animation rate | display refresh rate, at most 120 Hz; 60 Hz when unknown | DaemonAnimation.swift:218; DaemonStatusLifecycle.swift:255 |
| Retarget launch velocity | capped at ω | RibbonProxyRenderer.swift:1905 |
| Settling bound for the longest motion | envelope under 0.1 % of travel | **estimated** (Core Animation's `settlingDuration` is Apple-internal) |
| What animates | positions on every frame; sizes change at once | **estimated** (the original resizes through Core Animation proxies, which Windows lacks) |

## Input, focus and config

| Value | Number / rule | Source |
| --- | --- | --- |
| `mod` | `ctrl+alt` | `Config.defaultMod`, Config.swift:99 |
| Shortcut layers | `mod` focuses; first free of cmd (Windows key) and shift moves; the other reaches monitors | `defaultKeys`, Config.swift:351 |
| Focus-follows-mouse delay | 50 ms (0–1000) | ConfigModels.swift:23 |
| Focus-follows-mouse max scroll | 0 (only fully visible windows) | ConfigModels.swift:22 |
| Config reload | 0.2 s after the last change; folder created, file never | `scheduleReload`, DaemonConfiguration.swift:85; `start`:42 |
| Config change check interval | 100 ms | **estimated** (the original gets file-system events) |
| Focus restored after a close, within | 400 ms | **estimated** (Windows activates the next window in Z order itself) |

## Built-in shortcuts

From `defaultKeys`, Config.swift:351; `cmd` is the Windows key.

| Keys | Command |
| --- | --- |
| `mod-left/right`, `mod-h/l` | focus-column left/right |
| `mod-up/down`, `mod-k/j` | focus-window up/down |
| `mod-home/end` | focus-column first/last |
| `mod-cmd-left/right`, `mod-cmd-h/l` | move-column left/right |
| `mod-cmd-up/down`, `mod-cmd-k/j` | move-window up/down |
| `mod-cmd-home/end` | move-column first/last |
| `mod-i/u`, `mod-pageup/pagedown` | focus-workspace up/down |
| `mod-cmd-i/u`, `mod-cmd-pageup/pagedown` | move-column-to-workspace up/down |
| `mod-shift-i/u`, `mod-shift-pageup/pagedown` | reorder-workspace up/down |
| `mod-shift-<arrow>`, `mod-shift-h/j/k/l` | focus-monitor |
| `mod-shift-cmd-<arrow>`, `mod-shift-cmd-h/j/k/l` | move-column-to-monitor |
| `mod-1` … `mod-9` | workspace by name or position |
| `mod-cmd-1` … `mod-cmd-9` | move column to that workspace |
| `mod-r`, `mod-equal` / `mod-minus` | cycle-width next / previous |
| `mod-f` | maximize-column |
| `mod-c` | center-column |
| `mod-semicolon` / `mod-quote` | join-window left / right |
| `mod-period` | unjoin-windows |
| `mod-leftbracket` / `mod-rightbracket` | consume-or-expel-window left / right |
| `mod-v`, `mod-shift-v` | toggle-floating, activate-floating |
| `mod-shift-comma/period` | focus-floating previous/next |
| `mod-o` | toggle-overview (not ported; shows a notice) |
| `mod-shift-slash` | toggle-cheatsheet |

## Which windows are managed (Windows-specific, **estimated**)

The original decides from macOS Accessibility roles, which Windows does not have.

- Ignored: hidden, cloaked, minimized (before adoption), child windows, Defi's own, and shell surfaces.
- Minimized managed windows: removed from `ws.columns` and `ws.floating` on minimize (so remaining windows expand and empty ordinary workspaces can stay alive without taking focus), retained in `State` with their workspace, monitor, layer, column index/width, and minimize sequence, and re-inserted at their saved slot on restore.
- Not tiled unless a rule forces it: tool windows, no-activate windows, captionless
  borderless popups, and windows under 40 px.
- Floating: owned windows (on their owner's workspace), `#32770` dialogs, modal-frame,
  always-on-top and fixed-size windows. A tiled window made floating keeps the frame
  it had, as in `toggleFocusedFloating` (CommandReducer.swift:729).
- Everything else tiles. `[[rules]] window = "force-tiled" | "force-floating"` override.
