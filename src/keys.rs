//! Accelerators such as `mod-shift-left`, the built-in shortcuts, and their Windows
//! virtual-key codes. Ported from Defi's `KeyBindings.swift` and `Config.defaultKeys`.
//! On Windows, `cmd` is the Windows key.

use std::collections::BTreeMap;

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;

/// Named keys and their virtual-key codes on a US layout. Punctuation names follow
/// the original; function keys and a few others are Windows additions.
pub fn virtual_key(name: &str) -> Option<u16> {
    if name.len() == 1 {
        let c = name.as_bytes()[0];
        if c.is_ascii_lowercase() {
            return Some((c - b'a' + 0x41) as u16);
        }
        if c.is_ascii_digit() {
            return Some(c as u16);
        }
    }
    if let Some(number) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        if (1..=24).contains(&number) {
            return Some(0x6F + number);
        }
    }
    Some(match name {
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "equal" => 0xBB,
        "minus" => 0xBD,
        "leftbracket" => 0xDB,
        "rightbracket" => 0xDD,
        "backslash" => 0xDC,
        "semicolon" => 0xBA,
        "quote" => 0xDE,
        "comma" => 0xBC,
        "period" => 0xBE,
        "slash" => 0xBF,
        "grave" => 0xC0,
        "space" => 0x20,
        "tab" => 0x09,
        "enter" | "return" => 0x0D,
        "escape" => 0x1B,
        "backspace" => 0x08,
        "delete" => 0x2E,
        "insert" => 0x2D,
        _ => return None,
    })
}

/// Characters behind the punctuation names, so `[` and `leftbracket` are one binding.
const SYMBOLS: &[(&str, &str)] = &[
    ("leftbracket", "["),
    ("rightbracket", "]"),
    ("backslash", "\\"),
    ("slash", "/"),
    ("semicolon", ";"),
    ("quote", "'"),
    ("minus", "-"),
    ("equal", "="),
    ("comma", ","),
    ("period", "."),
    ("grave", "`"),
];

pub fn canonical_key_name(key: &str) -> String {
    SYMBOLS
        .iter()
        .find(|(_, symbol)| *symbol == key)
        .map(|(name, _)| name.to_string())
        .unwrap_or_else(|| key.to_string())
}

fn modifier_name(name: &str) -> &str {
    match name {
        "command" | "win" | "windows" | "super" | "meta" => "cmd",
        "option" => "alt",
        "control" => "ctrl",
        other => other,
    }
}

/// The canonical form of an accelerator: sorted modifiers then the key, joined by `-`.
/// `None` when it is malformed.
pub fn normalized_accelerator(accelerator: &str, mod_value: &str) -> Option<String> {
    let lower = accelerator.to_lowercase();
    let mut parts: Vec<&str> = lower.split('-').collect();
    if parts.len() < 2 || parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    let key = canonical_key_name(parts.pop()?);
    if virtual_key(&key).is_none() && !(key.chars().count() == 1 && !key.trim().is_empty()) {
        return None;
    }
    let mut modifiers: Vec<String> = Vec::new();
    for part in parts {
        let expanded = if part == "mod" { mod_value.to_lowercase() } else { part.to_string() };
        for name in expanded.split('+') {
            let name = modifier_name(name.trim());
            if !["cmd", "alt", "ctrl", "shift"].contains(&name) {
                return None;
            }
            modifiers.push(name.to_string());
        }
    }
    modifiers.sort();
    modifiers.dedup();
    modifiers.push(key);
    Some(modifiers.join("-"))
}

/// The `RegisterHotKey` modifier flags and the key name of a normalized accelerator.
pub fn hotkey_parts(normalized: &str) -> (u32, String) {
    let mut parts: Vec<&str> = normalized.split('-').collect();
    let key = parts.pop().unwrap_or_default().to_string();
    let modifiers = parts.iter().fold(0, |flags, part| {
        flags
            | match *part {
                "alt" => MOD_ALT,
                "ctrl" => MOD_CONTROL,
                "shift" => MOD_SHIFT,
                "cmd" => MOD_WIN,
                _ => 0,
            }
    });
    (modifiers, key)
}

/// Later layers win on the same normalized chord; malformed entries are kept as written
/// so validation can reject them.
pub fn merging_key_bindings(
    defaults: &BTreeMap<String, String>,
    overrides: &BTreeMap<String, String>,
    mod_value: &str,
) -> BTreeMap<String, String> {
    let mut chords: BTreeMap<String, (String, String)> = BTreeMap::new();
    for layer in [defaults, overrides] {
        for (accelerator, command) in layer {
            let chord = normalized_accelerator(accelerator, mod_value).unwrap_or_else(|| accelerator.clone());
            chords.insert(chord, (accelerator.clone(), command.clone()));
        }
    }
    chords.into_values().collect()
}

/// The built-in shortcuts. `mod` focuses, the first of Command (the Windows key) and
/// Shift that `mod` lacks moves, and the other one reaches other monitors; a layer with
/// no free modifier stays unbound.
pub fn default_keys(workspace_names: &[String], mod_value: &str) -> BTreeMap<String, String> {
    let used: Vec<String> = normalized_accelerator("mod-a", mod_value)
        .unwrap_or_default()
        .split('-')
        .map(str::to_string)
        .collect();
    let mut free: Vec<&str> = ["cmd", "shift"].into_iter().filter(|m| !used.iter().any(|u| u == m)).collect();
    let mv = if free.is_empty() { None } else { Some(free.remove(0)) };
    let monitor = free.first().copied();
    let m = "mod";
    let move_key = mv.map(|x| format!("{m}-{x}")).unwrap_or_else(|| "!move".into());
    let monitor_key = monitor.map(|x| format!("{m}-{x}")).unwrap_or_else(|| "!monitor".into());
    let move_monitor_key = match (mv, monitor) {
        (Some(mv), Some(monitor)) => format!("{m}-{monitor}-{mv}"),
        _ => "!both".into(),
    };
    let mut result: BTreeMap<String, String> = BTreeMap::new();
    let mut bind = |accelerator: String, command: &str| {
        result.insert(accelerator, command.to_string());
    };
    bind(format!("{m}-home"), "focus-column first");
    bind(format!("{m}-end"), "focus-column last");
    bind(format!("{move_key}-home"), "move-column first");
    bind(format!("{move_key}-end"), "move-column last");
    bind(format!("{m}-u"), "focus-workspace down");
    bind(format!("{m}-i"), "focus-workspace up");
    bind(format!("{m}-pagedown"), "focus-workspace down");
    bind(format!("{m}-pageup"), "focus-workspace up");
    bind(format!("{move_key}-u"), "move-column-to-workspace down");
    bind(format!("{move_key}-i"), "move-column-to-workspace up");
    bind(format!("{move_key}-pagedown"), "move-column-to-workspace down");
    bind(format!("{move_key}-pageup"), "move-column-to-workspace up");
    bind(format!("{monitor_key}-u"), "reorder-workspace down");
    bind(format!("{monitor_key}-i"), "reorder-workspace up");
    bind(format!("{monitor_key}-pagedown"), "reorder-workspace down");
    bind(format!("{monitor_key}-pageup"), "reorder-workspace up");
    bind(format!("{m}-leftbracket"), "consume-or-expel-window left");
    bind(format!("{m}-rightbracket"), "consume-or-expel-window right");
    bind(format!("{m}-period"), "unjoin-windows");
    bind(format!("{m}-semicolon"), "join-window left");
    bind(format!("{m}-quote"), "join-window right");
    bind(format!("{m}-r"), "cycle-width next");
    bind(format!("{m}-minus"), "cycle-width previous");
    bind(format!("{m}-equal"), "cycle-width next");
    bind(format!("{m}-f"), "maximize-column");
    bind(format!("{m}-c"), "center-column");
    bind(format!("{m}-v"), "toggle-floating");
    bind(format!("{m}-shift-f"), "toggle-float-app");
    bind(format!("{m}-shift-v"), "activate-floating");
    bind(format!("{m}-shift-comma"), "focus-floating previous");
    bind(format!("{m}-shift-period"), "focus-floating next");
    bind(format!("{m}-tab"), "cycle-windows next");
    bind(format!("{m}-shift-tab"), "cycle-windows previous");
    bind(format!("{m}-n"), "cycle-windows next");
    bind(format!("{m}-shift-n"), "cycle-windows previous");
    bind(format!("{m}-comma"), "open-settings");
    bind(format!("{m}-o"), "toggle-overview");
    bind(format!("{m}-shift-slash"), "toggle-cheatsheet");
    for (arrow, letter, direction) in [("left", "h", "left"), ("right", "l", "right"), ("up", "k", "up"), ("down", "j", "down")] {
        let horizontal = direction == "left" || direction == "right";
        for key in [arrow, letter] {
            let focus = if horizontal { format!("focus-column {direction}") } else { format!("focus-window {direction}") };
            let mv = if horizontal { format!("move-column {direction}") } else { format!("move-window {direction}") };
            bind(format!("{m}-{key}"), &focus);
            bind(format!("{move_key}-{key}"), &mv);
            bind(format!("{monitor_key}-{key}"), &format!("focus-monitor {direction}"));
            bind(format!("{move_monitor_key}-{key}"), &format!("move-column-to-monitor {direction}"));
        }
    }
    for number in 1..=9usize {
        if let Some(workspace) = workspace_names.get(number - 1) {
            bind(format!("{m}-{number}"), &format!("workspace {workspace}"));
            bind(format!("{move_key}-{number}"), &format!("move-column-to-workspace-name {workspace}"));
        } else {
            bind(format!("{m}-{number}"), &format!("focus-workspace-position {number}"));
            bind(format!("{move_key}-{number}"), &format!("move-column-to-workspace-position {number}"));
        }
    }
    result.retain(|accelerator, _| !accelerator.starts_with('!'));
    // When `mod` already includes Shift or Command, the binding with fewer added
    // modifiers wins the chord they share.
    let added = |accelerator: &str| ["-shift-", "-cmd-"].iter().filter(|m| accelerator.contains(*m)).count();
    let mut merged = BTreeMap::new();
    for count in [2, 1, 0] {
        let layer: BTreeMap<String, String> =
            result.iter().filter(|(a, _)| added(a) == count).map(|(a, c)| (a.clone(), c.clone())).collect();
        merged = merging_key_bindings(&merged, &layer, mod_value);
    }
    merged
}
