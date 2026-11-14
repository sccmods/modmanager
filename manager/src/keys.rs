//! Press-a-key binding. Only keys the mods' shared ParseKey understands are offered, written with
//! the names the INI comments list, so whatever is captured here is exactly what the game reads.

/// (virtual-key code, name written to the INI, label shown).
const KEYS: &[(u8, &str, &str)] = &[
    (0x04, "Mouse3", "MIDDLE MOUSE"),
    (0x05, "Mouse4", "MOUSE 4"),
    (0x06, "Mouse5", "MOUSE 5"),
    (0x08, "Backspace", "BACKSPACE"),
    (0x09, "Tab", "TAB"),
    (0x13, "Pause", "PAUSE"),
    (0x14, "CapsLock", "CAPS LOCK"),
    (0x21, "PageUp", "PAGE UP"),
    (0x22, "PageDown", "PAGE DOWN"),
    (0x23, "End", "END"),
    (0x24, "Home", "HOME"),
    (0x25, "Left", "LEFT ARROW"),
    (0x26, "Up", "UP ARROW"),
    (0x27, "Right", "RIGHT ARROW"),
    (0x28, "Down", "DOWN ARROW"),
    (0x2D, "Insert", "INSERT"),
    (0x2E, "Delete", "DELETE"),
    (0x6A, "Multiply", "NUMPAD *"),
    (0x6B, "Add", "NUMPAD +"),
    (0x6D, "Subtract", "NUMPAD -"),
    (0x6E, "Decimal", "NUMPAD ."),
    (0x6F, "Divide", "NUMPAD /"),
    (0x91, "ScrollLock", "SCROLL LOCK"),
    (0xA0, "LShift", "LEFT SHIFT"),
    (0xA1, "RShift", "RIGHT SHIFT"),
    (0xA2, "LCtrl", "LEFT CTRL"),
    (0xA3, "RCtrl", "RIGHT CTRL"),
    (0xA4, "LAlt", "LEFT ALT"),
    (0xA5, "RAlt", "RIGHT ALT"),
    (0xBB, "=", "="),
    (0xBC, ",", ","),
    (0xBD, "-", "-"),
    (0xBE, ".", "."),
    (0xBF, "/", "/"),
    (0xC0, "`", "`"),
    (0xDB, "[", "["),
    (0xDD, "]", "]"),
];

/// Other spellings the parser also reads, for showing existing values.
const ALIASES: &[(&str, &str)] = &[
    ("MMB", "Mouse3"),
    ("PgUp", "PageUp"),
    ("PgDn", "PageDown"),
    ("Ins", "Insert"),
    ("Del", "Delete"),
    ("Ctrl", "CTRL"),
    ("Shift", "SHIFT"),
    ("Alt", "ALT"),
];

/// The INI name for a key code, if the game's mods accept it.
pub fn name(vk: u8) -> Option<String> {
    match vk {
        b'A'..=b'Z' | b'0'..=b'9' => Some((vk as char).to_string()),
        0x60..=0x69 => Some(format!("NumPad{}", vk - 0x60)),
        0x70..=0x87 => Some(format!("F{}", vk - 0x70 + 1)),
        _ => KEYS.iter().find(|(v, _, _)| *v == vk).map(|(_, n, _)| n.to_string()),
    }
}

/// A stored key value in one spelling, for comparing bindings (None when unbound).
pub fn canon(value: &str) -> Option<String> {
    let v = value.trim();
    if v.is_empty() || v == "0" || v.eq_ignore_ascii_case("none") {
        return None;
    }
    let v = ALIASES.iter().find(|(a, _)| a.eq_ignore_ascii_case(v)).map(|(_, n)| *n).unwrap_or(v);
    Some(v.to_ascii_lowercase())
}

/// How a stored key value reads on screen.
pub fn label(value: &str) -> String {
    let v = value.trim();
    let v = ALIASES.iter().find(|(a, _)| a.eq_ignore_ascii_case(v)).map(|(_, n)| *n).unwrap_or(v);
    if let Some((_, _, l)) = KEYS.iter().find(|(_, n, _)| n.eq_ignore_ascii_case(v)) {
        return l.to_string();
    }
    let up = v.to_ascii_uppercase();
    if let Some(d) = up.strip_prefix("NUMPAD") {
        return format!("NUMPAD {d}");
    }
    up
}

/// Every key code the capture looks at: the accepted ones plus anything else a player might press
/// (so an unsupported key can be reported instead of silently ignored).
pub fn is_candidate(vk: u8) -> bool {
    // Skip mouse 1/2 (they click the UI) and the generic Shift/Ctrl/Alt codes, which are always
    // down together with their left / right versions.
    !matches!(vk, 0x00 | 0x01 | 0x02 | 0x10 | 0x11 | 0x12)
}

pub fn down(vk: u8) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

/// All keys currently held.
pub fn held() -> [bool; 256] {
    let mut h = [false; 256];
    for vk in 1..=255u8 {
        h[vk as usize] = down(vk);
    }
    h
}

/// True while one of this process's windows is in front (keys pressed in other apps are ignored).
pub fn app_in_front() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let w = GetForegroundWindow();
        if w.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
        pid == std::process::id()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_the_parser_list() {
        assert_eq!(name(b'V').as_deref(), Some("V"));
        assert_eq!(name(0x79).as_deref(), Some("F10"));
        assert_eq!(name(0x87).as_deref(), Some("F24"));
        assert_eq!(name(0x63).as_deref(), Some("NumPad3"));
        assert_eq!(name(0xA2).as_deref(), Some("LCtrl"));
        assert_eq!(name(0x05).as_deref(), Some("Mouse4"));
        assert_eq!(name(0xBA), None); // ;
        assert_eq!(name(0x20), None); // space
        assert_eq!(name(0x0D), None); // enter
        assert_eq!(label("pageup"), "PAGE UP");
        assert_eq!(label("PgDn"), "PAGE DOWN");
        assert_eq!(label("numpad4"), "NUMPAD 4");
        assert_eq!(label("F10"), "F10");
    }
}
