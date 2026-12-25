# Windows installer

Download `Defi-Windows-0.1.0-x64-Setup.exe` from the [v0.1.0 release](https://github.com/whitewookie32/defi-windows/releases/tag/v0.1.0). It packages the existing November 24, 2026 Windows binaries; they have not been rebuilt for this installer.

Quit Defi from its notification-area icon and close Defi Settings before installing, upgrading or uninstalling. Setup installs for the current user, defaults to `%LOCALAPPDATA%\Programs\Defi`, and adds Start menu entries for Defi, Settings and uninstall. It bundles the full commented `config.example.toml` in the install directory as a reference; Defi writes only a minimal `%APPDATA%\defi\config.toml` (with changed keys, or a starter comment pointing to `config.example.toml`) when saving or opening a missing config. It does not enable automatic startup or launch the window manager. Uninstall is also available in Windows Settings and preserves `%APPDATA%\defi` and user-added files.

The installer is unsigned. Compilation and payload integrity were checked on macOS; Windows installation, upgrade, uninstall and application behavior remain untested.

## Build from the release package

Install [NSIS 3](https://nsis.sourceforge.io/Download), download and extract `Defi-Windows-x64.zip` from the release, and compile `defi.nsi`. `PAYLOAD_DIR` must point to the extracted `Defi-Windows` folder containing both executables and the five accompanying files. Use absolute paths for both definitions.

macOS/Linux:

```sh
makensis -DPAYLOAD_DIR=/absolute/path/Defi-Windows -DOUTPUT_FILE=/absolute/path/Defi-Windows-0.1.0-x64-Setup.exe defi.nsi
```

Windows PowerShell:

```powershell
& 'C:\Program Files (x86)\NSIS\makensis.exe' '/DPAYLOAD_DIR=C:\absolute\path\Defi-Windows' '/DOUTPUT_FILE=C:\absolute\path\Defi-Windows-0.1.0-x64-Setup.exe' .\defi.nsi
```

NSIS supports silent installation and uninstall with `/S`. Use `/D=C:\chosen\folder` as the final argument to override the install location. See the [NSIS command-line reference](https://nsis.sourceforge.io/Docs/Chapter3.html).
