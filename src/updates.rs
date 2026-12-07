//! Updating: the updater's hooks, and a background check of MiniBoard's GitHub Releases.
//! A new version is downloaded in the background but installed only when asked, from the
//! tray menu or the settings window.

use std::ptr::null_mut;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use velopack::sources::{FileSource, GithubSource, UpdateSource};
use velopack::{UpdateCheck, UpdateManager, VelopackApp, VelopackAsset};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegOpenKeyExW,
    RegSetValueExW,
};

use crate::actions::wide;
use crate::{editor, log, overlay};

const REPOSITORY: &str = "https://github.com/lsariol/miniboard";
pub const RELEASES: &str = "https://github.com/lsariol/miniboard/releases";
/// The installer's entry in Installed apps; the ID is the AppId in installer/miniboard.iss.
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{4246E6D1-528C-4C5B-93C6-AD17204DFF54}_is1";
// GitHub allows 60 unsigned requests an hour from one address; this uses a few a day.
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(60);
// Long enough to answer the settings window's question about unsaved changes.
const SETTINGS_CLOSE_WAIT: Duration = Duration::from_secs(120);
const MESSAGE_TIME: Duration = Duration::from_secs(10);

/// What the tray menu says about updates.
#[derive(Clone, PartialEq)]
pub enum Status {
    Checking,
    UpToDate,
    Available(String),
    CheckFailed,
}

enum Request {
    /// Check now; `report` shows the result on screen.
    Check {
        report: bool,
    },
    Install,
}

/// None in a copy that can't update, such as one built from source.
static STATUS: Mutex<Option<Status>> = Mutex::new(None);
static REQUESTS: Mutex<Option<Sender<Request>>> = Mutex::new(None);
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
        message(
            format!("MiniBoard updated to {version}"),
            format!("What's new: {RELEASES}"),
        );
    }
}

/// What the tray menu should say; None when this copy can't update.
pub fn status() -> Option<Status> {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Checks for a new version now and shows the result.
pub fn check_now() {
    send(Request::Check { report: true });
}

/// Installs the new version: closes the settings window, quits, and starts again updated.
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

fn message(title: String, body: String) {
    overlay::show(overlay::View::Message { title, body }, MESSAGE_TIME);
}

/// Checks for updates in the background, in an installed copy; a copy built from source
/// has nothing to update.
pub fn start() {
    // To try an update before publishing it: a folder that package.ps1 wrote.
    let source: Box<dyn UpdateSource> = match std::env::var_os("MINIBOARD_UPDATES_FROM") {
        Some(folder) => Box::new(FileSource::new(folder)),
        None => Box::new(GithubSource::new(REPOSITORY, None, false)),
    };
    let Ok(manager) = UpdateManager::new_boxed(source, None, None) else {
        return;
    };
    let (requests, received) = mpsc::channel();
    *REQUESTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(requests);
    set_status(Status::Checking);
    thread::spawn(move || {
        let mut announced = None;
        let mut next_check = Instant::now() + FIRST_CHECK_AFTER;
        loop {
            let wait = next_check.saturating_duration_since(Instant::now());
            match received.recv_timeout(wait) {
                Ok(Request::Check { report }) => check(&manager, report, &mut announced),
                Ok(Request::Install) => install_update(&manager),
                Err(RecvTimeoutError::Timeout) => {
                    check(&manager, false, &mut announced);
                    next_check = Instant::now() + CHECK_EVERY;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
}

/// Looks for a newer version and downloads it, so installing it later is quick. Says so
/// on screen once per new version, and always when `report` is set.
fn check(manager: &UpdateManager, report: bool, announced: &mut Option<String>) {
    let current = env!("CARGO_PKG_VERSION");
    let version = match find_update(manager) {
        Ok(Some(update)) => update.Version.to_string(),
        Ok(None) => {
            set_status(Status::UpToDate);
            if report {
                message(
                    "MiniBoard is up to date".into(),
                    format!("Version {current} is the newest."),
                );
            }
            return;
        }
        Err(e) => {
            // Usually no internet connection; worth a log line, not a message.
            log::info(&e);
            set_status(Status::CheckFailed);
            if report {
                message("Couldn't check for updates".into(), e);
            }
            return;
        }
    };
    set_status(Status::Available(version.clone()));
    if report || announced.as_deref() != Some(version.as_str()) {
        message(
            format!("MiniBoard {version} is available"),
            "To install it, right-click the MiniBoard icon and choose \"Update available\".".into(),
        );
        *announced = Some(version);
    }
}

/// The newest version, downloaded and ready to install; None when this one is newest.
fn find_update(manager: &UpdateManager) -> Result<Option<VelopackAsset>, String> {
    if let Some(pending) = manager.get_update_pending_restart() {
        return Ok(Some(pending));
    }
    let check = manager.check_for_updates().map_err(|e| {
        format!("Updates: couldn't reach GitHub ({e}). MiniBoard tries again later.")
    })?;
    let UpdateCheck::UpdateAvailable(info) = check else {
        return Ok(None);
    };
    let version = &info.TargetFullRelease.Version;
    manager.download_updates(&info, None).map_err(|e| {
        format!(
            "Updates: the download of version {version} failed ({e}). MiniBoard tries again later."
        )
    })?;
    log::info(&format!("Updates: downloaded version {version}."));
    Ok(Some(info.TargetFullRelease.clone()))
}

fn install_update(manager: &UpdateManager) {
    if editor::close_open() {
        let deadline = Instant::now() + SETTINGS_CLOSE_WAIT;
        while editor::is_open() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(200));
        }
        if editor::is_open() {
            message(
                "Update not installed".into(),
                "The settings window is still open. Close it, then choose \"Update available\" again."
                    .into(),
            );
            return;
        }
    }
    let update = match find_update(manager) {
        Ok(Some(update)) => update,
        Ok(None) => {
            set_status(Status::UpToDate);
            return;
        }
        Err(e) => {
            log::error(&e);
            message("Update not installed".into(), e);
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
        message("Update not installed".into(), e);
        return;
    }
    overlay::close();
}

/// Whether this user can write to the folder MiniBoard is installed in; not in an install
/// for all users, in Program Files.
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
