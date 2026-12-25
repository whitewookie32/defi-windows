# Store Saved Layouts and per-display settings in config.toml

Per-display **Display Fill**, column split ratios, and **Saved Layouts** live inside `config.toml` rather than a separate JSON state file, edited through one shared `toml_edit` persistence module. Because `defi.exe` already watches and hot-reloads `config.toml`, any change from **Layout Studio** takes effect immediately, comments and hand-written rules survive round-trips, and users have one versionable config file.

## Considered Options

- Separate JSON file (as in the HTML prototype's `localStorage` state): rejected because it splits configuration across two files, adds a second file watcher, and breaks hand-editing consistency.
