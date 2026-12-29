//! Named Windows mutexes, which tell MiniBoard's processes what another one is doing.

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE,
};

use crate::actions::wide;

/// Exists for as long as this value, or its process, does.
pub struct NamedMutex(HANDLE);

impl NamedMutex {
    /// None when another process already has it, or Windows refuses.
    pub fn create(name: &str) -> Option<NamedMutex> {
        let name = wide(name);
        // SAFETY: the name is a valid wide string that outlives the call.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        let taken = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if handle.is_null() {
            return None;
        }
        let mutex = NamedMutex(handle);
        (!taken).then_some(mutex)
    }

    pub fn exists(name: &str) -> bool {
        let name = wide(name);
        // SAFETY: the name is a valid wide string that outlives the call.
        let handle = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
        if handle.is_null() {
            return false;
        }
        unsafe { CloseHandle(handle) };
        true
    }
}

impl Drop for NamedMutex {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW and is closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mutex_lasts_as_long_as_its_owner() {
        let name = "Local\\MiniBoardTestMutex";
        assert!(!NamedMutex::exists(name));
        let first = NamedMutex::create(name).unwrap();
        assert!(NamedMutex::exists(name));
        assert!(NamedMutex::create(name).is_none());
        drop(first);
        assert!(!NamedMutex::exists(name));
    }
}
