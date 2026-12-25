# Render Window Rail as a native Win32 overlay backed by a cross-OS model

The **Window Rail** is modelled in a cross-platform Rust module (geometry, hover-notch state, item ordering, minimized tracking, hit-testing, and preview rendering) and drawn on Windows as a lightweight native Win32 borderless tool window (`WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`) inside `defi.exe`. This avoids running a second GPU/Rune process per monitor, guarantees the rail never steals keyboard focus, keeps zero-pixel edge reservation at rest, and lets every rail behavior be unit-tested and screenshot-verified off Windows.

## Considered Options

- Second Rune GPU window process for the rail: rejected due to multi-monitor GPU overhead, IPC latency for one-click focus switching, and focus-activation risk.
- Widening raw parked-window slivers (`PARKED_SLIVER_WIDTH`): rejected because it cannot show OS-minimized or floating windows and breaks on shared monitor edges under `contain_to_monitor`.
