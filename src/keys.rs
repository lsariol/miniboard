//! Key combinations from the settings file, and typed text, sent through SendInput.

use std::mem::size_of;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput,
};

pub const VK_SHIFT: u16 = 0x10;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_MENU: u16 = 0x12;
pub const VK_LWIN: u16 = 0x5B;
pub const VK_ESCAPE: u16 = 0x1B;
const VK_RETURN: u16 = 0x0D;
const VK_TAB: u16 = 0x09;
const VK_NUMPAD0: u16 = 0x60;
const VK_F1: u16 = 0x70;

/// Every named key besides letters, digits, F1-F24 and Numpad0-9. The first name for a key
/// is the one written to the settings. Punctuation is named as on a US keyboard.
const NAMES: &[(&str, u16)] = &[
    ("Ctrl", VK_CONTROL),
    ("Control", VK_CONTROL),
    ("Shift", VK_SHIFT),
    ("Alt", VK_MENU),
    ("Win", VK_LWIN),
    ("Windows", VK_LWIN),
    ("Enter", VK_RETURN),
    ("Return", VK_RETURN),
    ("Tab", VK_TAB),
    ("Space", 0x20),
    ("Esc", VK_ESCAPE),
    ("Escape", VK_ESCAPE),
    ("Backspace", 0x08),
    ("Delete", 0x2E),
    ("Del", 0x2E),
    ("Insert", 0x2D),
    ("Ins", 0x2D),
    ("Home", 0x24),
    ("End", 0x23),
    ("PageUp", 0x21),
    ("PgUp", 0x21),
    ("PageDown", 0x22),
    ("PgDn", 0x22),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("PrintScreen", 0x2C),
    ("PrtSc", 0x2C),
    ("Pause", 0x13),
    ("CapsLock", 0x14),
    ("NumLock", 0x90),
    ("ScrollLock", 0x91),
    ("Menu", 0x5D),
    ("Mute", 0xAD),
    ("VolumeDown", 0xAE),
    ("VolumeUp", 0xAF),
    ("NextTrack", 0xB0),
    ("PrevTrack", 0xB1),
    ("StopMedia", 0xB2),
    ("PlayPause", 0xB3),
    ("NumpadMultiply", 0x6A),
    ("NumpadAdd", 0x6B),
    ("NumpadSubtract", 0x6D),
    ("NumpadDecimal", 0x6E),
    ("NumpadDivide", 0x6F),
    (";", 0xBA),
    ("Semicolon", 0xBA),
    ("=", 0xBB),
    ("Equals", 0xBB),
    ("Plus", 0xBB),
    (",", 0xBC),
    ("Comma", 0xBC),
    ("-", 0xBD),
    ("Minus", 0xBD),
    (".", 0xBE),
    ("Period", 0xBE),
    ("/", 0xBF),
    ("Slash", 0xBF),
    ("`", 0xC0),
    ("Backtick", 0xC0),
    ("[", 0xDB),
    ("OpenBracket", 0xDB),
    ("\\", 0xDC),
    ("Backslash", 0xDC),
    ("]", 0xDD),
    ("CloseBracket", 0xDD),
    ("'", 0xDE),
    ("Quote", 0xDE),
];

/// Virtual-key codes, modifiers first, pressed in order and released in reverse.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyCombo(Vec<u16>);

impl KeyCombo {
    /// Parses text like "F13", "Ctrl+Shift+F10" or "Alt+Tab".
    pub fn parse(text: &str) -> Result<KeyCombo, String> {
        let mut keys = Vec::new();
        for part in text.split('+') {
            let name = part.trim();
            let vk = key_code(name).ok_or_else(|| {
                format!("unknown key \"{name}\" in \"{text}\". Use names like Ctrl, Shift, Alt, Win, A, 5, F13, Enter, Home, Minus.")
            })?;
            keys.push(vk);
        }
        Ok(KeyCombo(keys))
    }

    /// The digit on the keyboard's top row, not the number pad: Windows turns Shift with a
    /// number pad digit into End, Home and the like, so Shift+1 would never arrive.
    pub fn digit(digit: u8) -> KeyCombo {
        KeyCombo(vec![b'0' as u16 + digit as u16])
    }

    pub fn press(&self) {
        let mut inputs = self.downs();
        inputs.extend(self.ups());
        send(&inputs);
    }

    /// Presses the keys and leaves them down until `let_go`.
    pub fn hold_down(&self) {
        send(&self.downs());
    }

    pub fn let_go(&self) {
        send(&self.ups());
    }

    fn downs(&self) -> Vec<INPUT> {
        self.0.iter().map(|&vk| key_input(vk, false)).collect()
    }

    fn ups(&self) -> Vec<INPUT> {
        self.0.iter().rev().map(|&vk| key_input(vk, true)).collect()
    }
}

/// Holds or releases a single key.
pub fn key(vk: u16, up: bool) {
    send(&[key_input(vk, up)]);
}

/// Types text as it is, whatever the keyboard's layout.
pub fn type_text(text: &str) {
    // In small groups, since some apps lose characters from one long burst.
    for group in text_inputs(text).chunks(40) {
        send(group);
        thread::sleep(Duration::from_millis(5));
    }
}

fn text_inputs(text: &str) -> Vec<INPUT> {
    let mut inputs = Vec::new();
    for unit in text.replace("\r\n", "\n").encode_utf16() {
        // As keys, since apps expect Enter and Tab rather than their characters.
        let vk = match unit {
            0x0A => Some(VK_RETURN),
            0x09 => Some(VK_TAB),
            _ => None,
        };
        for up in [false, true] {
            inputs.push(match vk {
                Some(vk) => key_input(vk, up),
                None => {
                    let up = if up { KEYEVENTF_KEYUP } else { 0 };
                    input(0, unit, KEYEVENTF_UNICODE | up)
                }
            });
        }
    }
    inputs
}

fn send(inputs: &[INPUT]) {
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
}

fn key_input(vk: u16, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { 0 };
    // Navigation keys share scan codes with the number pad unless marked extended.
    if matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B..=0x5D | 0x6F | 0x90 | 0xAD..=0xB3) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
    input(vk, scan, flags)
}

fn input(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn key_code(name: &str) -> Option<u16> {
    let lower = name.to_ascii_lowercase();
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        return (1..=24).contains(&n).then(|| VK_F1 - 1 + n);
    }
    if let Some(n) = lower
        .strip_prefix("numpad")
        .and_then(|n| n.parse::<u16>().ok())
    {
        return (n <= 9).then(|| VK_NUMPAD0 + n);
    }
    if name.len() == 1 {
        let c = name.chars().next()?.to_ascii_uppercase();
        if c.is_ascii_alphanumeric() {
            return Some(c as u16);
        }
    }
    NAMES
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
        .map(|&(_, vk)| vk)
}

/// A key's name in the settings file; None for keys MiniBoard can't press.
pub fn key_name(vk: u16) -> Option<String> {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => Some(char::from(vk as u8).to_string()),
        VK_NUMPAD0..=0x69 => Some(format!("Numpad{}", vk - VK_NUMPAD0)),
        VK_F1..=0x87 => Some(format!("F{}", vk - VK_F1 + 1)),
        _ => NAMES
            .iter()
            .find(|&&(_, known)| known == vk)
            .map(|(name, _)| name.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_combinations() {
        assert_eq!(KeyCombo::parse("F13").unwrap().0, vec![0x7C]);
        assert_eq!(
            KeyCombo::parse("Ctrl+Shift+F10").unwrap().0,
            vec![0x11, 0x10, 0x79]
        );
        assert_eq!(KeyCombo::parse("alt + o").unwrap().0, vec![0x12, 0x4F]);
        assert_eq!(KeyCombo::parse("Numpad7").unwrap().0, vec![0x67]);
        assert_eq!(KeyCombo::parse("Ctrl+-").unwrap().0, vec![0x11, 0xBD]);
        assert_eq!(KeyCombo::parse("ctrl+minus").unwrap().0, vec![0x11, 0xBD]);
    }

    #[test]
    fn digits_are_top_row_keys() {
        // VK '1' to '9', the same keys "1" to "9" parse to; never VK_NUMPAD1 (0x61).
        assert_eq!(KeyCombo::digit(1).0, vec![0x31]);
        assert_eq!(KeyCombo::digit(9).0, KeyCombo::parse("9").unwrap().0);
    }

    #[test]
    fn rejects_unknown_keys() {
        assert!(KeyCombo::parse("Ctrl+Banana").is_err());
        assert!(KeyCombo::parse("F25").is_err());
        assert!(KeyCombo::parse("").is_err());
    }

    #[test]
    fn every_key_name_reads_back_as_its_key() {
        let mut named = 0;
        for vk in 0..=0xFFu16 {
            if let Some(name) = key_name(vk) {
                assert_eq!(key_code(&name), Some(vk), "{name}");
                named += 1;
            }
        }
        assert!(named > 100);
    }

    #[test]
    fn text_is_typed_as_characters_and_lines_as_enter() {
        // "é" is one unit, "😀" two; each unit goes down and up.
        assert_eq!(text_inputs("aé😀").len(), 8);
        let lines = text_inputs("a\r\nb");
        assert_eq!(lines.len(), 6);
        // SAFETY: every input made here is a keyboard one.
        let vk = |i: usize| unsafe { lines[i].Anonymous.ki.wVk };
        assert_eq!((vk(0), vk(2), vk(4)), (0, VK_RETURN, 0));
    }
}
