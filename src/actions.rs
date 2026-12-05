//! Runs a button's action: press keys, open something, or toggle a note.

use std::path::Path;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowTextW, IsWindowVisible, PostMessageW, SW_SHOWNORMAL,
    SetForegroundWindow, WM_CLOSE,
};

use crate::config::ActionKind;
use crate::keys::{self, KeyCombo, VK_MENU};
use crate::log;

pub fn run(kind: &ActionKind) {
    match kind {
        ActionKind::Keys(combo) => combo.press(),
        // Light shows, layers and number mode belong to the controller.
        ActionKind::Show(_) | ActionKind::Layer(_) | ActionKind::Numbers => {}
        ActionKind::Run(target) => open(target),
        ActionKind::Note(path) => {
            // Saving and closing waits on the note's window, so keep it off the board's thread.
            let path = path.clone();
            thread::spawn(move || toggle_note(&path));
        }
    }
}

/// Opens a program, file or web address the way Explorer would.
fn open(target: &str) {
    // ShellExecute reports success with a value above 32.
    let result = shell_open(target, None);
    if result <= 32 {
        log::error(&format!(
            "Actions: could not open \"{target}\" (code {result}). Check the path in the settings."
        ));
    }
}

/// Opens a text file in its usual editor, or in Notepad when it has none (as .toml often hasn't).
pub fn open_text(path: &Path) {
    let file = path.to_string_lossy();
    if shell_open(&file, None) <= 32 && shell_open("notepad.exe", Some(&file)) <= 32 {
        log::error(&format!("Actions: could not open \"{file}\"."));
    }
}

fn shell_open(target: &str, parameters: Option<&str>) -> isize {
    let parameters = parameters.map(wide);
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            wide("open").as_ptr(),
            wide(target).as_ptr(),
            parameters.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            std::ptr::null(),
            SW_SHOWNORMAL,
        ) as isize
    }
}

/// Opens the note, or saves and closes it when its window is already open.
fn toggle_note(path: &Path) {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        log::error(&format!(
            "Actions: note path \"{}\" has no file name.",
            path.display()
        ));
        return;
    };
    let Some((window, title)) = find_window(&name) else {
        if !path.exists()
            && let Err(e) = std::fs::write(path, "")
        {
            log::error(&format!(
                "Actions: could not create note {} ({e}).",
                path.display()
            ));
            return;
        }
        open(&path.to_string_lossy());
        return;
    };

    // Unsaved editors put "*" before the file name.
    if title.starts_with('*') && bring_to_front(window) {
        if let Ok(save) = KeyCombo::parse("Ctrl+S") {
            save.press();
        }
        thread::sleep(Duration::from_millis(300));
    }
    unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
}

/// Windows only lets the app the user is typing in change focus; a tapped Alt counts as typing.
fn bring_to_front(window: HWND) -> bool {
    keys::key(VK_MENU, false);
    unsafe { SetForegroundWindow(window) };
    keys::key(VK_MENU, true);
    thread::sleep(Duration::from_millis(150));
    unsafe { GetForegroundWindow() == window }
}

fn find_window(file_name: &str) -> Option<(HWND, String)> {
    struct Search {
        needle: String,
        found: Option<(HWND, String)>,
    }

    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> i32 {
        let search = unsafe { &mut *(data as *mut Search) };
        if unsafe { IsWindowVisible(window) } == 0 {
            return 1;
        }
        let mut buf = [0u16; 512];
        let len = unsafe { GetWindowTextW(window, buf.as_mut_ptr(), buf.len() as i32) };
        let title = String::from_utf16_lossy(&buf[..len.max(0) as usize]);
        if title.to_lowercase().contains(&search.needle) {
            search.found = Some((window, title));
            return 0;
        }
        1
    }

    let mut search = Search {
        needle: file_name.to_lowercase(),
        found: None,
    };
    unsafe { EnumWindows(Some(visit), &mut search as *mut Search as LPARAM) };
    search.found
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}
