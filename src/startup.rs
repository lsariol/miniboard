//! Starting with Windows: a value under the user's Run key that names this program.

use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyValueW};

use crate::actions::wide;
use crate::installed;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// The installer uses the same name, after the ID in inlay.toml.
const NAME: &str = "MiniBoard";

/// Whether Windows starts this copy of MiniBoard at sign-in.
pub fn enabled() -> bool {
    match (registered(), program()) {
        (Some(command), Some(ours)) => starts(&command, &ours),
        _ => false,
    }
}

/// Makes Windows start this copy at sign-in, or stops it.
pub fn set(on: bool) -> Result<(), String> {
    let status = if on {
        let program = program().ok_or("Start with Windows: couldn't find MiniBoard's own path.")?;
        installed::write(RUN_KEY, NAME, &format!("\"{}\"", program.display()))
    } else {
        let (key, name) = (wide(RUN_KEY), wide(NAME));
        // SAFETY: both names are valid wide strings that outlive the call.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }
    };
    if status == ERROR_SUCCESS || (!on && registered().is_none()) {
        Ok(())
    } else {
        Err(format!(
            "Start with Windows: Windows refused the change (error {status}). Try again from the tray menu."
        ))
    }
}

/// What starts this copy: the launcher, as the installer sets it, or the program itself in
/// a copy built from source.
fn program() -> Option<PathBuf> {
    installed::launcher().or_else(|| std::env::current_exe().ok())
}

/// Whether a command starts this program, whatever arguments follow.
fn starts(command: &str, program: &Path) -> bool {
    let command = command.trim();
    let started = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => command,
    };
    installed::same_path(Path::new(started), program)
}

fn registered() -> Option<String> {
    installed::read(RUN_KEY, NAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_commands_that_start_this_copy() {
        let ours = Path::new(r"C:\Apps\MiniBoard\MiniBoard.exe");
        assert!(starts(r#""C:\Apps\MiniBoard\MiniBoard.exe""#, ours));
        assert!(starts(r#""c:\apps\miniboard\miniboard.exe" --quiet"#, ours));
        assert!(starts(r"C:\Apps\MiniBoard\MiniBoard.exe", ours));
        assert!(!starts(r#""D:\Other\MiniBoard.exe""#, ours));
        assert!(!starts("", ours));
    }
}
