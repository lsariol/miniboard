//! Records a key combination for a button. A keyboard hook sees every key before Windows
//! and the window do, so Ctrl+C and the Windows key can be recorded like any other.

use std::ptr::null_mut;
use std::sync::Mutex;

use eframe::egui;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::{RAWINPUTDEVICE, RIDEV_REMOVE, RegisterRawInputDevices};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetWindowThreadProcessId, HC_ACTION, HHOOK,
    KBDLLHOOKSTRUCT, LLKHF_UP, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
};

use crate::keys::{VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_SHIFT, key_name};

/// The modifiers in the order they're written.
const MODIFIERS: [u16; 4] = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN];

#[derive(Clone, Debug, PartialEq)]
pub enum Recorded {
    /// A combination as the settings file has it, such as "Ctrl+Shift+F10".
    Keys(String),
    Cancelled,
    /// A key MiniBoard can't press.
    Unknown,
}

/// The keys pressed so far.
#[derive(Default)]
struct Progress {
    /// Modifiers that are down, by their place in MODIFIERS.
    held: [bool; 4],
    recorded: Option<Recorded>,
}

impl Progress {
    /// Takes one key event; true when it was part of the recording, so nothing else gets it.
    fn key(&mut self, vk: u16, up: bool) -> bool {
        let vk = either_side(vk);
        let modifier = MODIFIERS.iter().position(|&m| m == vk);
        if up {
            let Some(i) = modifier.filter(|&i| self.held[i]) else {
                // It was already down when recording started.
                return false;
            };
            // Let go without another key: the modifiers are the combination.
            if self.recorded.is_none() {
                self.recorded = Some(Recorded::Keys(self.names().join("+")));
            }
            self.held[i] = false;
            return true;
        }
        if self.recorded.is_some() {
            return true;
        }
        if let Some(i) = modifier {
            self.held[i] = true;
            return true;
        }
        self.recorded = Some(if vk == VK_ESCAPE && self.held == [false; 4] {
            Recorded::Cancelled
        } else {
            match key_name(vk) {
                Some(name) => {
                    let mut names = self.names();
                    names.push(name);
                    Recorded::Keys(names.join("+"))
                }
                None => Recorded::Unknown,
            }
        });
        true
    }

    fn names(&self) -> Vec<String> {
        MODIFIERS
            .iter()
            .zip(self.held)
            .filter(|(_, held)| *held)
            .filter_map(|(&vk, _)| key_name(vk))
            .collect()
    }
}

/// A modifier's code whichever side of the keyboard it's on.
fn either_side(vk: u16) -> u16 {
    match vk {
        0xA0 | 0xA1 => VK_SHIFT,
        0xA2 | 0xA3 => VK_CONTROL,
        0xA4 | 0xA5 => VK_MENU,
        0x5C => VK_LWIN,
        _ => vk,
    }
}

/// What the hook writes to; None while nothing is recorded.
static PROGRESS: Mutex<Option<(Progress, egui::Context)>> = Mutex::new(None);

/// Records until dropped. Windows calls the hook on the thread that made it, which must be
/// the window's.
pub struct Recorder {
    hook: HHOOK,
}

impl Recorder {
    pub fn start(ctx: &egui::Context) -> Result<Recorder, String> {
        *PROGRESS.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((Progress::default(), ctx.clone()));
        stop_raw_keyboard();
        // SAFETY: the hook function lives as long as the program.
        let hook = unsafe {
            SetWindowsHookExW(
                WH_KEYBOARD_LL,
                Some(on_key),
                GetModuleHandleW(std::ptr::null()),
                0,
            )
        };
        if hook.is_null() {
            return Err(format!(
                "Windows won't let MiniBoard record keys ({}). Type them instead, such as Ctrl+C.",
                std::io::Error::last_os_error()
            ));
        }
        Ok(Recorder { hook })
    }

    pub fn finished(&self) -> Option<Recorded> {
        let progress = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        progress.as_ref().and_then(|(p, _)| p.recorded.clone())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // SAFETY: the hook came from SetWindowsHookExW and is removed only here.
        unsafe { UnhookWindowsHookEx(self.hook) };
        *PROGRESS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && window_in_front() {
        let event = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let mut progress = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((progress, ctx)) = progress.as_mut()
            && progress.key(event.vkCode as u16, event.flags & LLKHF_UP != 0)
        {
            ctx.request_repaint();
            return 1;
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

/// Windows skips a program's keyboard hook while that program's window is in front and
/// gets raw keyboard input. The window toolkit asks for raw input, which nothing here uses.
fn stop_raw_keyboard() {
    let keyboard = RAWINPUTDEVICE {
        // The USB numbers for a keyboard.
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: RIDEV_REMOVE,
        hwndTarget: null_mut(),
    };
    // SAFETY: one device, of the size given. It fails only when nothing was registered.
    unsafe { RegisterRawInputDevices(&keyboard, 1, size_of::<RAWINPUTDEVICE>() as u32) };
}

/// Whether the person is in the settings window; keys for other apps are theirs.
fn window_in_front() -> bool {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == unsafe { GetCurrentProcessId() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::KeyCombo;

    /// Presses the keys in order, without letting go, and returns what was recorded.
    fn record(keys: &[u16]) -> Option<Recorded> {
        let mut progress = Progress::default();
        for &vk in keys {
            assert!(progress.key(vk, false));
        }
        progress.recorded
    }

    #[test]
    fn records_what_the_window_would_swallow() {
        let keys = |text: &str| Some(Recorded::Keys(text.into()));
        assert_eq!(record(&[0xA2, 0x43]), keys("Ctrl+C"));
        assert_eq!(record(&[0x5B, 0xA0, 0x53]), keys("Shift+Win+S"));
        assert_eq!(record(&[0xA3, 0xBD]), keys("Ctrl+-"));
        assert_eq!(record(&[0x7C]), keys("F13"));
        assert!(KeyCombo::parse("Shift+Win+S").is_ok());
        assert_eq!(record(&[0xA2]), None);
    }

    #[test]
    fn escape_cancels_only_by_itself() {
        assert_eq!(record(&[0x1B]), Some(Recorded::Cancelled));
        assert_eq!(
            record(&[0xA2, 0xA0, 0x1B]),
            Some(Recorded::Keys("Ctrl+Shift+Esc".into()))
        );
        assert_eq!(record(&[0xFF]), Some(Recorded::Unknown));
    }

    #[test]
    fn modifiers_alone_are_recorded_when_let_go() {
        let mut progress = Progress::default();
        // Enter was down before recording started, so its release isn't part of it.
        assert!(!progress.key(0x0D, true));
        progress.key(0xA2, false);
        progress.key(0xA4, false);
        assert!(progress.key(0xA2, true));
        assert_eq!(progress.recorded, Some(Recorded::Keys("Ctrl+Alt".into())));
    }
}
