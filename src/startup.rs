//! Starting with Windows: a value under the user's Run key that names this program.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

use crate::actions::wide;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "MiniBoard";

/// Whether Windows starts this copy of MiniBoard at sign-in.
pub fn enabled() -> bool {
    match (registered(), command()) {
        (Some(value), Some(ours)) => value.eq_ignore_ascii_case(&ours),
        _ => false,
    }
}

/// Makes Windows start this copy at sign-in, or stops it.
pub fn set(on: bool) -> Result<(), String> {
    let (key, name) = (wide(RUN_KEY), wide(NAME));
    let status = if on {
        let command = command().ok_or("Start with Windows: couldn't find MiniBoard's own path.")?;
        let value = wide(&command);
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
    } else {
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

/// Removes the Run value if it starts this copy, leaving one that starts another copy.
pub fn remove_if_ours() {
    if enabled() {
        let _ = set(false);
    }
}

fn command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\"", exe.display()))
}

fn registered() -> Option<String> {
    let (key, name) = (wide(RUN_KEY), wide(NAME));
    let mut buffer = [0u16; 1024];
    let mut size = (buffer.len() * 2) as u32;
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
