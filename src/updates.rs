//! Updating: the updater's hooks, and a check of MiniBoard's GitHub Releases at most once
//! a day. A new version is downloaded and installed only when asked, from the tray menu
//! or the settings window.

use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use velopack::sources::{FileSource, GithubSource, UpdateSource};
use velopack::{UpdateCheck, UpdateManager, VelopackApp, VelopackAsset};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegOpenKeyExW,
    RegSetValueExW,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

use crate::actions::wide;
use crate::overlay::View;
use crate::{config, editor, log, overlay};

const REPOSITORY: &str = "https://github.com/lsariol/miniboard";
pub const RELEASES: &str = "https://github.com/lsariol/miniboard/releases";
/// The installer's entry in Installed apps; the ID is the AppId in installer/miniboard.iss.
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{4246E6D1-528C-4C5B-93C6-AD17204DFF54}_is1";
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
// Out of the way of everything else that starts at sign-in.
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(10 * 60);
// Usually no internet connection yet; sooner than a day later.
const RETRY_AFTER: Duration = Duration::from_secs(60 * 60);
// "An update is available" waits until the keyboard and mouse have been still this long.
const IDLE_BEFORE_MESSAGE: Duration = Duration::from_secs(3 * 60);
const IDLE_CHECK: Duration = Duration::from_secs(30);
// Long enough to answer the settings window's question about unsaved changes.
const SETTINGS_CLOSE_WAIT: Duration = Duration::from_secs(120);
const MESSAGE_TIME: Duration = Duration::from_secs(10);

/// What the tray menu says about updates.
#[derive(Clone, PartialEq)]
pub enum Status {
    NotChecked,
    Checking,
    UpToDate,
    Available(String),
    CheckFailed,
}

enum Request {
    /// Check now and show the result.
    Check,
    Install,
}

/// What the last check found, kept between runs so restarts don't check again.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    /// When GitHub was last asked, in seconds since 1970 (UTC).
    checked: u64,
    /// The newest version it had.
    latest: String,
    /// The newest version already announced on screen.
    announced: String,
}

/// None in a copy that can't update, such as one built from source.
static STATUS: Mutex<Option<Status>> = Mutex::new(None);
static REQUESTS: Mutex<Option<Sender<Request>>> = Mutex::new(None);
static INSTALLED: OnceLock<String> = OnceLock::new();
/// The version MiniBoard was just updated to, to say so once it's running.
static UPDATED_TO: OnceLock<String> = OnceLock::new();

/// Runs the updater's hooks; must be the first thing `main` does. When the updater
/// starts the program only to run a hook, the process exits here.
pub fn hooks() {
    VelopackApp::build()
        // A downloaded update waits until it's asked for, rather than installing at startup.
        .set_auto_apply_on_startup(false)
        .on_after_update_fast_callback(|version| record_version(&version.to_string()))
        .on_restarted(|version| {
            let _ = UPDATED_TO.set(version.to_string());
        })
        .run();
}

/// Says which version MiniBoard was updated to, when it was just restarted by an update.
pub fn announce() {
    if let Some(version) = UPDATED_TO.get() {
        log::info(&format!("Updated to {version}."));
        news(
            format!("MiniBoard updated to {version}"),
            format!("What's new: {RELEASES}"),
        );
    }
}

/// The version running: what the updater installed, or what was built from source.
pub fn current() -> &'static str {
    INSTALLED
        .get()
        .map_or(env!("CARGO_PKG_VERSION"), String::as_str)
}

/// What the tray menu should say; None when this copy can't update.
pub fn status() -> Option<Status> {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Checks for a new version now and shows the result.
pub fn check_now() {
    send(Request::Check);
}

/// Installs the new version: closes the settings window, downloads it, quits, and starts
/// again updated.
pub fn install() {
    send(Request::Install);
}

fn send(request: Request) {
    if let Some(requests) = REQUESTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = requests.send(request);
    }
}

fn set_status(status: Status) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = Some(status);
}

fn news(title: String, body: String) {
    overlay::show(View::news(title, body), MESSAGE_TIME);
}

fn problem(title: &str, body: String) {
    overlay::show(View::problem(title, body), MESSAGE_TIME);
}

/// Starts the daily check, in an installed copy; a copy built from source has nothing to
/// update.
pub fn start() {
    // To try an update before publishing it: a folder that package.ps1 wrote.
    let source: Box<dyn UpdateSource> = match std::env::var_os("MINIBOARD_UPDATES_FROM") {
        Some(folder) => Box::new(FileSource::new(folder)),
        None => Box::new(GithubSource::new(REPOSITORY, None, false)),
    };
    let Ok(manager) = UpdateManager::new_boxed(source, None, None) else {
        return;
    };
    let _ = INSTALLED.set(manager.get_current_version_as_string());
    let mut saved = load();
    set_status(if newer(&saved.latest, current()) {
        Status::Available(saved.latest.clone())
    } else if saved.checked > 0 {
        Status::UpToDate
    } else {
        Status::NotChecked
    });
    let (requests, received) = mpsc::channel();
    *REQUESTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(requests);
    thread::spawn(move || {
        let due = Duration::from_secs(saved.checked) + CHECK_EVERY;
        let mut next_check = Instant::now() + FIRST_CHECK_AFTER.max(due.saturating_sub(now()));
        loop {
            let mut wait = next_check.saturating_duration_since(Instant::now());
            if unannounced(&saved).is_some() {
                wait = wait.min(IDLE_CHECK);
            }
            match received.recv_timeout(wait) {
                Ok(Request::Check) => {
                    next_check = Instant::now() + check(&manager, &mut saved, true);
                }
                Ok(Request::Install) => install_update(&manager, &mut saved),
                Err(RecvTimeoutError::Timeout) if Instant::now() >= next_check => {
                    next_check = Instant::now() + check(&manager, &mut saved, false);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if let Some(version) = unannounced(&saved)
                && idle_for() >= IDLE_BEFORE_MESSAGE
            {
                announce_available(&version, &mut saved);
            }
        }
    });
}

/// Asks GitHub for the newest version, and returns how long until the next check.
/// `report` shows the result on screen straight away.
fn check(manager: &UpdateManager, saved: &mut Saved, report: bool) -> Duration {
    let before = status();
    set_status(Status::Checking);
    let result = manager.check_for_updates();
    let found = match result {
        Ok(UpdateCheck::UpdateAvailable(info)) => Some(info.TargetFullRelease.Version.to_string()),
        Ok(_) => None,
        Err(e) => {
            let e = format!("Updates: couldn't reach GitHub ({e}). MiniBoard tries again later.");
            // Usually no internet connection; worth a log line, not a message.
            log::info(&e);
            // What an earlier check found still stands.
            set_status(match before {
                Some(Status::Available(version)) => Status::Available(version),
                _ => Status::CheckFailed,
            });
            if report {
                problem("Couldn't check for updates", e);
            }
            return RETRY_AFTER;
        }
    };
    saved.checked = now().as_secs();
    match found {
        Some(version) => {
            log::info(&format!("Updates: version {version} is available."));
            saved.latest = version.clone();
            set_status(Status::Available(version.clone()));
            if report {
                announce_available(&version, saved);
            }
        }
        None => {
            saved.latest = current().into();
            set_status(Status::UpToDate);
            if report {
                news(
                    "MiniBoard is up to date".into(),
                    format!("Version {} is the newest.", current()),
                );
            }
        }
    }
    save(saved);
    CHECK_EVERY
}

/// A version found but not yet announced on screen.
fn unannounced(saved: &Saved) -> Option<String> {
    match status() {
        Some(Status::Available(version)) if saved.announced != version => Some(version),
        _ => None,
    }
}

fn announce_available(version: &str, saved: &mut Saved) {
    news(
        format!("MiniBoard {version} is available"),
        "To install it, right-click the MiniBoard icon and choose \"Install update\".".into(),
    );
    saved.announced = version.into();
    save(saved);
}

fn install_update(manager: &UpdateManager, saved: &mut Saved) {
    if editor::close_open() {
        let deadline = Instant::now() + SETTINGS_CLOSE_WAIT;
        while editor::is_open() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(200));
        }
        if editor::is_open() {
            problem(
                "Update not installed",
                "The settings window is still open. Close it, then choose \"Install update\" again."
                    .into(),
            );
            return;
        }
    }
    let update = match download(manager) {
        Ok(Some(update)) => update,
        Ok(None) => {
            saved.latest = current().into();
            save(saved);
            set_status(Status::UpToDate);
            news(
                "MiniBoard is up to date".into(),
                format!("Version {} is the newest.", current()),
            );
            return;
        }
        Err(e) => {
            log::error(&e);
            problem("Update not installed", e);
            return;
        }
    };
    log::info(&format!("Updates: installing version {}.", update.Version));
    // Velopack explains why it needs administrator permission before Windows asks for it.
    let silent = install_folder_writable();
    if let Err(e) =
        manager.wait_exit_then_apply_updates(&update, silent, true, Vec::<String>::new())
    {
        let e = format!(
            "Updates: couldn't start the installer ({e}). Try again from the tray menu, or download version {} from {RELEASES}.",
            update.Version
        );
        log::error(&e);
        problem("Update not installed", e);
        return;
    }
    overlay::close();
}

/// Downloads the newest version and returns it; None when this one is newest.
fn download(manager: &UpdateManager) -> Result<Option<VelopackAsset>, String> {
    if let Some(pending) = manager.get_update_pending_restart() {
        return Ok(Some(pending));
    }
    let check = manager.check_for_updates().map_err(|e| {
        format!(
            "Updates: couldn't reach GitHub ({e}). Check the internet connection and try again."
        )
    })?;
    let UpdateCheck::UpdateAvailable(info) = check else {
        return Ok(None);
    };
    let version = &info.TargetFullRelease.Version;
    news(
        format!("Downloading MiniBoard {version}"),
        "MiniBoard restarts when it's ready.".into(),
    );
    manager.download_updates(&info, None).map_err(|e| {
        format!(
            "Updates: the download of version {version} failed ({e}). Try again from the tray menu."
        )
    })?;
    log::info(&format!("Updates: downloaded version {version}."));
    Ok(Some(info.TargetFullRelease.clone()))
}

/// How long since the last keypress or mouse movement anywhere in Windows.
fn idle_for() -> Duration {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return Duration::ZERO;
    }
    // Both count milliseconds since Windows started, wrapping every 49 days.
    let now = unsafe { GetTickCount() };
    Duration::from_millis(now.wrapping_sub(info.dwTime) as u64)
}

fn now() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

/// Whether version `a` is newer than `b`; false when either isn't a plain version.
fn newer(a: &str, b: &str) -> bool {
    let parse = |v: &str| {
        v.split('.')
            .map(str::parse::<u64>)
            .collect::<Result<Vec<_>, _>>()
            .ok()
    };
    match (parse(a), parse(b)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

fn saved_path() -> PathBuf {
    config::data_dir().join("updates.toml")
}

fn load() -> Saved {
    std::fs::read_to_string(saved_path())
        .ok()
        .and_then(|text| toml::from_str(&text).ok())
        .unwrap_or_default()
}

fn save(saved: &Saved) {
    let written = toml::to_string(saved)
        .map_err(|e| e.to_string())
        .and_then(|text| std::fs::write(saved_path(), text).map_err(|e| e.to_string()));
    if let Err(e) = written {
        log::info(&format!(
            "Updates: couldn't save when it last checked ({e}); it checks again at the next start."
        ));
    }
}

/// Whether this user can write to the folder MiniBoard is installed in; not in an install
/// for all users, in Program Files, which v0.2.0's installer offered.
fn install_folder_writable() -> bool {
    let Some(root) = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.to_path_buf()))
    else {
        return false;
    };
    let probe = root.join(".miniboard-write-test");
    let writable = std::fs::File::create(&probe).is_ok();
    let _ = std::fs::remove_file(probe);
    writable
}

/// Sets the version Windows' Installed apps shows, which the installer wrote and an
/// update leaves behind. Does nothing for a copy the installer didn't install.
fn record_version(version: &str) {
    let (key, name, value) = (wide(UNINSTALL_KEY), wide("DisplayVersion"), wide(version));
    // Installed for this user, or for all users; an update for all users runs as administrator.
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut handle: HKEY = null_mut();
        unsafe {
            if RegOpenKeyExW(root, key.as_ptr(), 0, KEY_SET_VALUE, &mut handle) != ERROR_SUCCESS {
                continue;
            }
            RegSetValueExW(
                handle,
                name.as_ptr(),
                0,
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            );
            RegCloseKey(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(newer("0.2.0", "0.1.9"));
        assert!(newer("0.10.0", "0.9.0"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.1.0", "0.2.0"));
        assert!(!newer("", "0.1.0"));
        assert!(!newer("0.2.0-rc.1", "0.1.0"));
    }

    #[test]
    fn reads_what_it_saved() {
        let saved = Saved {
            checked: 1_800_000_000,
            latest: "0.2.0".into(),
            announced: "0.1.5".into(),
        };
        let back: Saved = toml::from_str(&toml::to_string(&saved).unwrap()).unwrap();
        assert_eq!(back.checked, 1_800_000_000);
        assert_eq!(back.latest, "0.2.0");
        assert_eq!(back.announced, "0.1.5");
    }
}
