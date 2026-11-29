//! Pure helpers: GPUI keystroke -> hotkey string ("ctrl+shift+A") and pretty display.

/// Build a hotkey string accepted by `global_hotkey::hotkey::HotKey::from_str`.
/// Letters/digits require at least one modifier (otherwise typing would trigger sounds);
/// F-keys may be used bare. Returns None for unsupported keys.
pub fn to_hotkey(ctrl: bool, alt: bool, shift: bool, win: bool, key: &str) -> Option<String> {
    let is_fkey = key.len() >= 2
        && key.starts_with('f')
        && key[1..].parse::<u8>().map(|n| (1..=24).contains(&n)).unwrap_or(false);
    let main = if key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()) {
        key.to_ascii_uppercase()
    } else if is_fkey {
        key.to_ascii_uppercase()
    } else if key == "space" {
        "SPACE".to_string()
    } else {
        return None;
    };
    let has_mod = ctrl || alt || shift || win;
    if !has_mod && !is_fkey {
        return None;
    }
    let mut parts = vec![];
    if ctrl { parts.push("ctrl".to_string()); }
    if alt { parts.push("alt".to_string()); }
    if shift { parts.push("shift".to_string()); }
    if win { parts.push("super".to_string()); }
    parts.push(main);
    Some(parts.join("+"))
}

/// "ctrl+shift+A" -> "Ctrl+Shift+A"
pub fn pretty(hotkey: &str) -> String {
    hotkey
        .split('+')
        .map(|t| match t {
            "ctrl" => "Ctrl".to_string(),
            "alt" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "super" => "Win".to_string(),
            "SPACE" => "Space".to_string(),
            other => other.to_string(),
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_need_modifier() {
        assert_eq!(to_hotkey(false, false, false, false, "a"), None);
        assert_eq!(to_hotkey(true, false, true, false, "a").as_deref(), Some("ctrl+shift+A"));
    }

    #[test]
    fn fkeys_work_bare() {
        assert_eq!(to_hotkey(false, false, false, false, "f5").as_deref(), Some("F5"));
        assert_eq!(to_hotkey(false, false, false, false, "f99"), None);
    }

    #[test]
    fn unsupported_and_pretty() {
        assert_eq!(to_hotkey(true, false, false, false, "enter"), None);
        assert_eq!(to_hotkey(true, true, false, false, "space").as_deref(), Some("ctrl+alt+SPACE"));
        assert_eq!(pretty("ctrl+alt+SPACE"), "Ctrl+Alt+Space");
    }
}
