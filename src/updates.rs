//! Updating: the updater's hooks, and a background check of MiniBoard's GitHub Releases
//! that downloads a new version and installs it while MiniBoard is idle.

use std::ptr::null_mut;
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use velopack::sources::GithubSource;
use velopack::{UpdateCheck, UpdateManager, VelopackApp, VelopackAsset};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegOpenKeyExW, RegSetValueExW,
};

use crate::actions::wide;
use crate::{controller, editor, log, overlay};

const REPOSITORY: &str = "https://github.com/lsariol/miniboard";
/// The installer's entry in Installed apps; the ID is the AppId in installer/miniboard.iss.
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{4246E6D1-528C-4C5B-93C6-AD17204DFF54}_is1";
const RELEASES: &str = "github.com/lsariol/miniboard/releases";
// GitHub allows 60 unsigned requests an hour from one address; this uses a few a day.
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(60);
// An update restarts MiniBoard, so it waits until no button has been pressed for this long.
const IDLE_BEFORE_INSTALL: Duration = Duration::from_secs(10 * 60);
const IDLE_CHECK: Duration = Duration::from_secs(60);
const MESSAGE_TIME: Duration = Duration::from_secs(10);

/// The version MiniBoard was just updated to, to say so once it's running.
static UPDATED_TO: OnceLock<String> = OnceLock::new();

/// Runs the updater's hooks; must be the first thing `main` does. When the updater
/// starts the program only to run a hook, the process exits here.
pub fn hooks() {
    VelopackApp::build()
        .on_after_update_fast_callback(|version| record_version(&version.to_string()))
        .on_restarted(|version| {
            let _ = UPDATED_TO.set(version.to_string());
        })
        .run();
}

/// Sets the version Windows' Installed apps shows, which the installer wrote and an
/// update leaves behind. Does nothing for a copy the installer didn't install.
fn record_version(version: &str) {
    let (key, name, value) = (wide(UNINSTALL_KEY), wide("DisplayVersion"), wide(version));
    let mut handle: HKEY = null_mut();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut handle,
        ) != ERROR_SUCCESS
        {
            return;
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

/// Says which version MiniBoard was updated to, when it was just restarted by an update.
pub fn announce() {
    if let Some(version) = UPDATED_TO.get() {
        log::info(&format!("Updated to {version}."));
        overlay::show(
            overlay::View::Message {
                title: format!("MiniBoard updated to {version}"),
                body: format!("What's new: {RELEASES}"),
            },
            MESSAGE_TIME,
        );
    }
}

/// Checks for updates in the background, in an installed copy; a copy built from source
/// has nothing to update.
pub fn start() {
    thread::spawn(|| {
        let source = GithubSource::new(REPOSITORY, None, false);
        let Ok(manager) = UpdateManager::new(source, None, None) else {
            return;
        };
        thread::sleep(FIRST_CHECK_AFTER);
        loop {
            match download(&manager) {
                Ok(Some(update)) => return install_when_idle(&manager, &update),
                Ok(None) => {}
                // Usually no internet connection; worth a log line, not a message.
                Err(e) => log::info(&e),
            }
            thread::sleep(CHECK_EVERY);
        }
    });
}

/// Downloads a newer version, if there is one, and returns it.
fn download(manager: &UpdateManager) -> Result<Option<VelopackAsset>, String> {
    if let Some(pending) = manager.get_update_pending_restart() {
        return Ok(Some(pending));
    }
    let check = manager.check_for_updates().map_err(|e| {
        format!(
            "Updates: couldn't check GitHub for a new version ({e}). MiniBoard tries again later."
        )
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

/// Waits until MiniBoard is idle and the settings window is closed, then quits so the
/// update installs and starts the new version.
fn install_when_idle(manager: &UpdateManager, update: &VelopackAsset) {
    while editor::is_open() || controller::idle_for() < IDLE_BEFORE_INSTALL {
        thread::sleep(IDLE_CHECK);
    }
    log::info(&format!("Updates: installing version {}.", update.Version));
    if let Err(e) = manager.wait_exit_then_apply_updates(update, true, true, Vec::<String>::new()) {
        log::error(&format!(
            "Updates: couldn't start the installer ({e}). Version {} installs when MiniBoard next starts.",
            update.Version
        ));
        return;
    }
    overlay::close();
}
