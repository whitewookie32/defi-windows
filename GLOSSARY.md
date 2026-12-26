# Defi for Windows

Scrollable-tiling window manager for Windows 10 and 11 that arranges windows on per-monitor strips and exposes a visual settings and layout editor.

## Language

**Display Fill**:
The percentage of a monitor's usable work area width allocated to its centered multi-window strip; bypassed when a lone window fills the screen.
_Avoid_: Extra width, side margin budget, inset percentage

**Display Setup**:
The set of currently connected monitors (for example, laptop-only versus docked with an external monitor) that scopes which **Saved Layouts** apply.
_Avoid_: Monitor mode, docked state, hardware profile

**Saved Layout**:
A named preset for a **Display Setup** storing each monitor's **Display Fill** and automatic column splits (two-window ratio and three-window center share).
_Avoid_: Workspace template, display preset, layout profile

**Layout Studio**:
The visual display-layout page inside Defi Settings for previewing monitors, adjusting **Display Fill** and column splits, and managing **Saved Layouts**.
_Avoid_: Display wizard, studio web app

**Window Rail**:
The tiny edge-anchored notch on a monitor that reserves no tiling space at rest and expands on hover into an overlay list for one-click switching across active, off-screen, and minimized windows.
_Avoid_: Minimized sidebar, dock bar, edge peek, sliver strip
