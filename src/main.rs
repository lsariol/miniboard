//! MiniBoard runs actions for a 3x3 macro pad over Raw HID, with layers and an on-screen overlay.

#![windows_subsystem = "windows"]

use std::process::ExitCode;

use miniboard::{actions, board, config, controller, editor, log, overlay, tray, updates};

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, FreeConsole, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    SetStdHandle,
};
use windows_sys::Win32::System::Threading::CreateMutexW;

const USAGE: &str = "Usage: miniboard [run | settings [firmware] | quit | bootloader | help]";

const HELP: &str = concat!(
    "MiniBoard ",
    env!("CARGO_PKG_VERSION"),
    " runs actions for the MiniBoard macro pad.

Usage: miniboard [command]

Commands:
  run          Start in the background (the default)
  settings     Open the settings window
  settings firmware
               Open it on the Firmware page, to put firmware on the board
  quit         Stop MiniBoard and close its settings window
  bootloader   Restart the board into flashing mode
  help         Show this help

Settings:  %AppData%\\MiniBoard\\config.toml (saved changes apply right away)
Log:       %AppData%\\MiniBoard\\miniboard.log"
);

fn main() -> ExitCode {
    // The installer starts the program with its own arguments; those end here.
    updates::hooks();
    // Without a console of its own, print to the terminal it was started from, if any.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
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
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let name = actions::wide("Local\\MiniBoard");
    let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if mutex.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return Err("MiniBoard is already running. Use \"miniboard quit\" to stop it.".into());
    }
    detach_console();
    config::ensure_exists()?;
    overlay::create()?;
    tray::create()?;
    std::thread::spawn(controller::run);
    log::info("Started.");
    updates::announce();
    updates::start();
    overlay::message_loop();
    tray::remove();
    editor::close_open();
    // Without this the board would wait 3 seconds, then reconnect, before showing it's offline.
    controller::QUITTING.store(true, std::sync::atomic::Ordering::Relaxed);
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
        // The old handles could be reused by something else; with none, printing does nothing.
        SetStdHandle(STD_OUTPUT_HANDLE, std::ptr::null_mut());
        SetStdHandle(STD_ERROR_HANDLE, std::ptr::null_mut());
    }
}

fn quit() -> Result<(), String> {
    let settings = editor::close_open();
    if overlay::quit_running() {
        eprintln!("✓ MiniBoard stopped. The board turns dim red.");
        Ok(())
    } else if settings {
        eprintln!("✓ The settings window is closing.");
        Ok(())
    } else {
        Err("MiniBoard isn't running.".into())
    }
}

fn bootloader() -> Result<(), String> {
    board::Board::open()?.enter_bootloader()?;
    eprintln!("✓ MiniBoard is restarting into flashing mode.");
    Ok(())
}
