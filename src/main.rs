//! MiniBoard runs actions for a 3x3 macro pad over Raw HID, with layers and an on-screen overlay.

#![windows_subsystem = "windows"]

use std::process::ExitCode;
use std::time::{Duration, Instant};

use miniboard::actions::wide;
use miniboard::instance::NamedMutex;
use miniboard::{board, config, controller, editor, log, overlay, tray, updates};

use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, FreeConsole, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
    STD_OUTPUT_HANDLE, SetStdHandle,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW,
};

/// Held by the running copy, so only one runs at a time.
const MUTEX: &str = "Local\\MiniBoard";
const QUIT_WAIT: Duration = Duration::from_secs(10);

const USAGE: &str = "Usage: miniboard [run | settings [firmware] | quit | bootloader | help]";

const HELP: &str = concat!(
    "MiniBoard ",
    env!("CARGO_PKG_VERSION"),
    " runs actions for the MiniBoard macro pad.

Usage: miniboard [command]

Commands:
  run          Start in the background (the default), or open the settings
               window when MiniBoard is already running
  settings     Open the settings window
  settings firmware
               Open it on the Firmware page, to put firmware on the board
  quit         Stop MiniBoard and close its settings window
  bootloader   Restart the board into flashing mode
  help         Show this help

Settings:  %AppData%\\MiniBoard\\config.toml (saved changes apply right away)
Log:       %LocalAppData%\\MiniBoard\\miniboard.log"
);

fn main() -> ExitCode {
    // The installer starts the program with its own arguments; those end here.
    updates::hooks();
    // Without a console of its own, print to the terminal it was started from, if any.
    let terminal = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } != 0;
    // With no console, a crash would vanish without a trace; keep it in the log.
    std::panic::set_hook(Box::new(|info| log::error(&format!("Crash: {info}"))));

    let command = std::env::args().nth(1);
    let result = match command.as_deref() {
        None | Some("run") => run(),
        Some("settings") => match std::env::args().nth(2).as_deref() {
            None => settings(editor::Page::Buttons),
            Some("firmware") => settings(editor::Page::Firmware),
            Some(other) => Err(format!(
                "Unknown page \"{other}\".
{USAGE}"
            )),
        },
        Some("quit") => quit(),
        Some("bootloader") => bootloader(),
        Some("help" | "-h" | "--help") => {
            println!("{HELP}");
            Ok(())
        }
        Some(other) => Err(format!("Unknown command \"{other}\".\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("✗ {e}");
            log::error(&e);
            // Started from the Start menu, there's nowhere else to say it. The other commands
            // are for scripts and the installer, which a message box would hold up.
            if !terminal && matches!(command.as_deref(), None | Some("run" | "settings")) {
                show_error(&e);
            }
            ExitCode::FAILURE
        }
    }
}

fn show_error(text: &str) {
    let (text, title) = (wide(text), wide("MiniBoard"));
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        )
    };
}

fn run() -> Result<(), String> {
    let Some(_running) = NamedMutex::create(MUTEX) else {
        eprintln!("MiniBoard is already running; opening its settings.");
        return settings(editor::Page::Buttons);
    };
    detach_console();
    config::ensure_exists()?;
    overlay::create()?;
    tray::create()?;
    log::info("Started.");
    // Before the controller starts, so a settings error is shown over it, not under.
    updates::announce();
    std::thread::spawn(controller::run);
    updates::start();
    overlay::message_loop();
    tray::remove();
    editor::close_open();
    controller::stop();
    board::log_retries();
    // Without this the board would wait 3 seconds, then reconnect, before showing it's offline.
    if let Ok(mut board) = board::Board::open() {
        let _ = board.goodbye();
    }
    log::info("Stopped.");
    Ok(())
}

fn settings(page: editor::Page) -> Result<(), String> {
    detach_console();
    editor::run(page)
}

/// Lets go of the terminal MiniBoard was started from, so closing it doesn't end MiniBoard.
fn detach_console() {
    unsafe {
        FreeConsole();
        // The old handles are dead or get reused by something else, which would stop the tray
        // from starting the settings window; with none, printing does nothing.
        SetStdHandle(STD_INPUT_HANDLE, std::ptr::null_mut());
        SetStdHandle(STD_OUTPUT_HANDLE, std::ptr::null_mut());
        SetStdHandle(STD_ERROR_HANDLE, std::ptr::null_mut());
    }
}

/// Asks MiniBoard and its settings window to close, and waits until they have, so the
/// installer can replace their files.
fn quit() -> Result<(), String> {
    let settings = editor::close_open();
    let tray = overlay::quit_running();
    if !settings && !tray {
        return Err("MiniBoard isn't running.".into());
    }
    let deadline = Instant::now() + QUIT_WAIT;
    while NamedMutex::exists(MUTEX) || editor::is_open() {
        if Instant::now() >= deadline {
            return Err(if editor::is_open() {
                "The settings window is still open: it's asking about unsaved changes or finishing a flash. Answer it, then try again."
            } else {
                "MiniBoard is still stopping after 10 seconds. End it in Task Manager, then try again."
            }
            .into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if tray {
        eprintln!("✓ MiniBoard stopped. The board turns dim red.");
    } else {
        eprintln!("✓ The settings window closed.");
    }
    Ok(())
}

fn bootloader() -> Result<(), String> {
    board::Board::open()?.enter_bootloader()?;
    eprintln!("✓ MiniBoard is restarting into flashing mode.");
    Ok(())
}
