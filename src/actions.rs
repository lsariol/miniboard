//! Runs a button's action: press keys, type text, open something, or toggle a note.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowTextW,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, PostMessageW, SW_SHOWNORMAL,
    SetForegroundWindow, WM_CLOSE,
};

use crate::config::ActionKind;
use crate::keys::{self, KeyCombo, VK_MENU};
use crate::log;

/// How long an opened note's window gets to appear.
const NOTE_WINDOW_WAIT: Duration = Duration::from_secs(5);
const NOTE_SAVE_WAIT: Duration = Duration::from_secs(2);

pub fn run(kind: &ActionKind) {
    match kind {
        ActionKind::Keys { combo, .. } => combo.press(),
        // Light shows, layers and number mode belong to the controller.
        ActionKind::Show(_) | ActionKind::Layer(_) | ActionKind::Numbers => {}
        // The rest can take a while, such as when Windows asks for administrator
        // permission, so they stay off the board's thread.
        ActionKind::Text(text) => {
            let text = text.clone();
            thread::spawn(move || keys::type_text(&text));
        }
        ActionKind::Run { target, args } => {
            let (target, args) = (target.clone(), args.clone());
            thread::spawn(move || open(&target, &args));
        }
        ActionKind::Note(path) => {
            let path = path.clone();
            thread::spawn(move || toggle_note(&path));
        }
    }
}

/// Opens a program, file or web address the way Explorer would.
fn open(target: &str, args: &str) {
    if let Err(e) = shell_open(target, args) {
        log::error(&format!(
            "Actions: could not open \"{target}\" ({e}). Check the path in the settings."
        ));
    }
}

/// Opens a text file in its usual editor, or in Notepad when it has none (as .toml often hasn't).
pub fn open_text(path: &Path) {
    let file = path.to_string_lossy();
    if shell_open(&file, "").is_err()
        && let Err(e) = shell_open("notepad.exe", &format!("\"{file}\""))
    {
        log::error(&format!("Actions: could not open \"{file}\" ({e})."));
    }
}

fn shell_open(target: &str, args: &str) -> std::io::Result<()> {
    let (verb, file, parameters) = (wide("open"), wide(target), wide(args));
    let directory = working_folder(target).map(|d| wide(&d.to_string_lossy()));
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    // This thread may end right after the call, so Windows must finish before returning.
    info.fMask = SEE_MASK_NOASYNC;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    if !args.is_empty() {
        info.lpParameters = parameters.as_ptr();
    }
    if let Some(directory) = &directory {
        info.lpDirectory = directory.as_ptr();
    }
    info.nShow = SW_SHOWNORMAL;
    // SAFETY: every string outlives the call, and COM is left as it was found.
    unsafe {
        let com = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let result = if ShellExecuteExW(&mut info) != 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        };
        if com >= 0 {
            CoUninitialize();
        }
        result
    }
}

/// The folder a program starts in: its own, as when opened from Explorer. None for web
/// addresses and names Windows looks up, and for shortcuts, which bring their own.
fn working_folder(target: &str) -> Option<PathBuf> {
    let path = Path::new(target);
    let shortcut = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
    if shortcut || !path.is_absolute() {
        return None;
    }
    path.parent().filter(|p| p.is_dir()).map(Path::to_path_buf)
}

// ---------- Notes ----------

/// The window a note was opened in, remembered so that no other window is ever closed.
#[derive(Clone, Copy)]
struct NoteWindow {
    window: isize,
    process: u32,
    /// The window appeared when the note was opened, so it holds nothing else.
    own: bool,
}

static NOTES: LazyLock<Mutex<HashMap<PathBuf, NoteWindow>>> = LazyLock::new(Mutex::default);

/// Opens the note, or saves and closes it when the window MiniBoard opened it in still
/// shows it.
fn toggle_note(path: &Path) {
    // Held throughout, so a second press waits for the first to finish.
    let mut notes = NOTES.lock().unwrap_or_else(|e| e.into_inner());
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        log::error(&format!(
            "Actions: note path \"{}\" has no file name.",
            path.display()
        ));
        return;
    };
    if let Some(note) = notes.get(path).copied()
        && still_shows(note, &name)
        && close_note(note, &name)
    {
        notes.remove(path);
        return;
    }
    notes.remove(path);
    if !path.exists()
        && let Err(e) = std::fs::write(path, "")
    {
        log::error(&format!(
            "Actions: could not create note {} ({e}).",
            path.display()
        ));
        return;
    }
    let before = visible_windows();
    open(&path.to_string_lossy(), "");
    let deadline = Instant::now() + NOTE_WINDOW_WAIT;
    while Instant::now() < deadline {
        let window = unsafe { GetForegroundWindow() };
        if !window.is_null() && shows_note(&title(window), &name) {
            notes.insert(
                path.to_path_buf(),
                NoteWindow {
                    window: window as isize,
                    process: process_of(window),
                    own: !before.contains(&(window as isize)),
                },
            );
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn still_shows(note: NoteWindow, name: &str) -> bool {
    let window = note.window as HWND;
    // Windows reuses window numbers, so the process must match too.
    let open = unsafe { IsWindow(window) } != 0;
    open && process_of(window) == note.process && shows_note(&title(window), name)
}

/// Whether a window with this title shows the note: editors put the file's name first,
/// after a "*" when it has unsaved changes.
fn shows_note(title: &str, name: &str) -> bool {
    let title = title.trim_start_matches('*').trim_start().to_lowercase();
    match title.strip_prefix(&name.to_lowercase()) {
        Some(rest) => rest.is_empty() || rest.starts_with(" - ") || rest.starts_with(" \u{2013} "),
        None => false,
    }
}

/// How to close a note without closing anything else.
#[derive(Debug, PartialEq)]
enum Closing {
    Window,
    /// Only the tab showing the note.
    Tab,
    /// The window holds other things too, and there's no safe way to close only the note.
    Leave,
}

/// `tabs` is how many tabs a Notepad window is known to have, or None in another editor.
fn how_to_close(tabs: Option<usize>, own: bool) -> Closing {
    match tabs {
        // A Notepad without tabs.
        Some(0) => Closing::Window,
        // Even for one: tabs it hasn't shown yet aren't counted. Closing the last tab
        // closes the window.
        Some(_) => Closing::Tab,
        None if own => Closing::Window,
        None => Closing::Leave,
    }
}

/// Saves and closes the note; false when it was left open.
fn close_note(note: NoteWindow, name: &str) -> bool {
    let window = note.window as HWND;
    let closing = how_to_close(notepad_tabs(window), note.own);
    if closing == Closing::Leave {
        return false;
    }
    if title(window).starts_with('*') {
        if !bring_to_front(window) {
            return false;
        }
        press("Ctrl+S");
        let deadline = Instant::now() + NOTE_SAVE_WAIT;
        while title(window).starts_with('*') {
            if Instant::now() >= deadline {
                log::warn(&format!(
                    "Actions: \"{name}\" didn't save, so it stays open."
                ));
                return true;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
    if closing == Closing::Tab {
        // The title is checked again, since the keys go to whichever tab is showing now.
        if !bring_to_front(window) || !shows_note(&title(window), name) {
            return false;
        }
        press("Ctrl+W");
    } else {
        unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
    }
    true
}

fn press(keys: &str) {
    if let Ok(combo) = KeyCombo::parse(keys) {
        combo.press();
    }
}

/// Windows only lets the app the user is typing in change focus; a tapped Alt counts as typing.
fn bring_to_front(window: HWND) -> bool {
    if unsafe { GetForegroundWindow() } == window {
        return true;
    }
    keys::key(VK_MENU, false);
    unsafe { SetForegroundWindow(window) };
    keys::key(VK_MENU, true);
    thread::sleep(Duration::from_millis(150));
    unsafe { GetForegroundWindow() == window }
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, &mut process) };
    process
}

fn title(window: HWND) -> String {
    let mut buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(window, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..len.max(0) as usize])
}

fn class(window: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(window, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..len.max(0) as usize])
}

/// How many tabs a Notepad window has shown so far; None when it isn't Notepad. Notepad has a text box
/// for each tab, and older versions without tabs have none by this name.
fn notepad_tabs(window: HWND) -> Option<usize> {
    unsafe extern "system" fn visit(window: HWND, count: LPARAM) -> i32 {
        if class(window) == "NotepadTextBox" {
            unsafe { *(count as *mut usize) += 1 };
        }
        1
    }
    if class(window) != "Notepad" {
        return None;
    }
    let mut count = 0usize;
    unsafe { EnumChildWindows(window, Some(visit), &mut count as *mut usize as LPARAM) };
    Some(count)
}

fn visible_windows() -> Vec<isize> {
    unsafe extern "system" fn visit(window: HWND, found: LPARAM) -> i32 {
        if unsafe { IsWindowVisible(window) } != 0 {
            unsafe { &mut *(found as *mut Vec<isize>) }.push(window as isize);
        }
        1
    }
    let mut found: Vec<isize> = Vec::new();
    unsafe { EnumWindows(Some(visit), &mut found as *mut Vec<isize> as LPARAM) };
    found
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_title_starting_with_the_name_shows_the_note() {
        assert!(shows_note("notes.txt - Notepad", "notes.txt"));
        assert!(shows_note("*Notes.txt - Notepad", "notes.txt"));
        assert!(shows_note("notes.txt", "notes.txt"));
        assert!(!shows_note("my notes.txt - Notepad", "notes.txt"));
        assert!(!shows_note("notes.txt.bak - Notepad", "notes.txt"));
        assert!(!shows_note("How to use notes.txt - Browser", "notes.txt"));
    }

    #[test]
    fn a_shared_window_is_never_closed() {
        assert_eq!(how_to_close(Some(0), false), Closing::Window);
        assert_eq!(how_to_close(Some(1), true), Closing::Tab);
        assert_eq!(how_to_close(Some(3), true), Closing::Tab);
        assert_eq!(how_to_close(None, true), Closing::Window);
        assert_eq!(how_to_close(None, false), Closing::Leave);
    }

    #[test]
    fn programs_start_in_their_own_folder() {
        let windows = std::env::var("SystemRoot").unwrap();
        assert_eq!(
            working_folder(&format!("{windows}\\explorer.exe")),
            Some(PathBuf::from(&windows))
        );
        assert_eq!(working_folder(&format!("{windows}\\x.lnk")), None);
        assert_eq!(working_folder("calc.exe"), None);
        assert_eq!(working_folder("https://example.com/a"), None);
    }
}
