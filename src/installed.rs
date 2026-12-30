//! The installed copy: where the installer put it, and its entry in Windows' Installed apps.

use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegGetValueW, RegSetKeyValueW,
};

use crate::actions::wide;

/// The installer's entry; it's named after the ID in inlay.toml.
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MiniBoard";

/// The program that shortcuts and Windows start in an installed copy, which stays the same
/// when an update replaces the rest. None in a copy built from source.
pub fn launcher() -> Option<PathBuf> {
    launcher_for(&std::env::current_exe().ok()?)
}

fn launcher_for(exe: &Path) -> Option<PathBuf> {
    let current = exe.parent()?;
    let launcher = current.parent()?.join("MiniBoard.exe");
    (current.ends_with("current") && launcher.is_file()).then_some(launcher)
}

/// Sets the version Installed apps shows, which an update leaves behind. Does nothing for a
/// copy that isn't listed there, such as a portable one.
pub fn record_version(version: &str) {
    let listed = read(ENTRY, "InstallLocation").map(PathBuf::from);
    let folder = launcher().and_then(|l| l.parent().map(Path::to_path_buf));
    if let (Some(listed), Some(folder)) = (listed, folder)
        && same_path(&listed, &folder)
    {
        write(ENTRY, "DisplayVersion", version);
    }
}

/// Whether two paths are the same, as Windows sees them.
pub fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .eq_ignore_ascii_case(&b.to_string_lossy())
}

/// A text value in the registry, under HKEY_CURRENT_USER.
pub fn read(key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut buffer = [0u16; 1024];
    let mut size = (buffer.len() * 2) as u32;
    // SAFETY: Windows writes at most `size` bytes to the buffer.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..len]))
}

/// Sets a text value in the registry, under HKEY_CURRENT_USER; returns Windows' status.
pub fn write(key: &str, name: &str, value: &str) -> u32 {
    let (key, name, value) = (wide(key), wide(name), wide(value));
    // SAFETY: the value is a wide string of the size given, with its closing zero.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_installed_copy_has_a_launcher() {
        let folder = std::env::temp_dir().join(format!("miniboard-folder-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("current")).unwrap();
        let installed = folder.join("current").join("miniboard.exe");
        let before = launcher_for(&installed);
        let launcher = folder.join("MiniBoard.exe");
        std::fs::write(&launcher, "").unwrap();
        let after = launcher_for(&installed);
        let elsewhere = launcher_for(&folder.join("other").join("miniboard.exe"));
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(before, None);
        assert_eq!(after, Some(launcher));
        assert_eq!(elsewhere, None);
    }
}
