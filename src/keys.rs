//! Key combinations from the settings file, pressed through SendInput.

use std::mem::size_of;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput,
};

pub const VK_MENU: u16 = 0x12;
const VK_NUMPAD0: u16 = 0x60;

/// Virtual-key codes, modifiers first, pressed in order and released in reverse.
#[derive(Clone, Debug)]
pub struct KeyCombo(Vec<u16>);

impl KeyCombo {
    /// Parses text like "F13", "Ctrl+Shift+F10" or "Alt+Tab".
    pub fn parse(text: &str) -> Result<KeyCombo, String> {
        let mut keys = Vec::new();
        for part in text.split('+') {
            let name = part.trim();
            let vk = key_code(name).ok_or_else(|| {
                format!("unknown key \"{name}\" in \"{text}\". Use names like Ctrl, Shift, Alt, Win, A, 5, F13, Enter, Home.")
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
        let mut inputs: Vec<INPUT> = self.0.iter().map(|&vk| key_input(vk, false)).collect();
        inputs.extend(self.0.iter().rev().map(|&vk| key_input(vk, true)));
        send(&inputs);
    }
}

/// Holds or releases a single key.
pub fn key(vk: u16, up: bool) {
    send(&[key_input(vk, up)]);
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
    if matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C | 0x6F) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16,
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
        return (1..=24).contains(&n).then(|| 0x6F + n);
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
    Some(match lower.as_str() {
        "ctrl" | "control" => 0x11,
        "shift" => 0x10,
        "alt" => VK_MENU,
        "win" | "windows" => 0x5B,
        "enter" | "return" => 0x0D,
        "tab" => 0x09,
        "space" => 0x20,
        "esc" | "escape" => 0x1B,
        "backspace" => 0x08,
        "delete" | "del" => 0x2E,
        "insert" | "ins" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" | "pgup" => 0x21,
        "pagedown" | "pgdn" => 0x22,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "printscreen" | "prtsc" => 0x2C,
        "pause" => 0x13,
        "mute" => 0xAD,
        "volumedown" => 0xAE,
        "volumeup" => 0xAF,
        "nexttrack" => 0xB0,
        "prevtrack" => 0xB1,
        "playpause" => 0xB3,
        _ => return None,
    })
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
}
