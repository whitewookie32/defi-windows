# Config validation

`defi` provides `--print-default-config` and `--check-config` to generate a commented starting config and validate any `config.toml` before running the window manager.

## Sub-features

- `config-print-default` prints the bundled `config.example.toml` to stdout.
- `config-check-valid` parses and validates a config file and prints its `mod`, workspace count, rule count, and shortcut count.
- `config-check-missing` treats a missing config path as valid built-in defaults (matching `Config::load`).
- `config-check-invalid` rejects invalid TOML, invalid field ranges, unknown workspaces, or conflicting keybindings with exit code `2` and an error message on stderr.

## How to get to it (user POV)

- Run `defi --print-default-config` in a terminal.
- Run `defi --check-config --config <path>` in a terminal.

## Driving it with defi

Preconditions:

- `./target/debug/defi` is built and Doctor passes.
- `mkdir -p "$PROOF_DIR/config-validation"`.

- **Print and validate default config.** Run `./target/debug/defi --print-default-config > "$VERIFY_TMP/default.toml"` and `./target/debug/defi --check-config --config "$VERIFY_TMP/default.toml" > "$PROOF_DIR/config-validation/valid.txt"`. Exit code is `0`; output contains `valid (mod = ctrl+alt, 4 workspaces, 10 rules, 89 shortcuts)`.
- **Reject invalid config.** Write `layout.gaps = 999` into `"$VERIFY_TMP/bad.toml"` and run `./target/debug/defi --check-config --config "$VERIFY_TMP/bad.toml" 2> "$PROOF_DIR/config-validation/invalid.stderr.txt"; echo $?`. Exit code is `2`; stderr contains `invalid value: layout.gaps`.

## Gotchas

- `defi --check-config` against a non-existent path succeeds with built-in defaults because `Config::load` treats `NotFound` as defaults; verify the target path exists when checking a specific file.
