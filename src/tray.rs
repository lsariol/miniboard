//! The icon in the notification area: click it to see the layer, right-click for a menu.

use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, FindWindowW,
    GetCursorPos, GetSystemMetrics, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, PostMessageW, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON,
    SM_CYSMICON, SendMessageW, SetForegroundWindow, SetMenuDefaultItem, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_COPYDATA, WM_LBUTTONUP, WM_NULL,
    WM_RBUTTONUP, WNDCLASSW, WS_POPUP,
};

use crate::actions::{self, wide};
use crate::lightshow::SHOW_SIZE;
use crate::{config, controller, log, overlay, startup};

const CLASS: &str = "MiniBoardTray";
const WM_TRAY: u32 = WM_APP + 2;
const ICON_ID: u32 = 1;
// The icon built into the program by build.rs.
const ICON_RESOURCE: usize = 1;

const MENU_LAYER: usize = 1;
const MENU_SETTINGS: usize = 2;
const MENU_LOG: usize = 3;
const MENU_QUIT: usize = 4;
const MENU_SETTINGS_FILE: usize = 5;
const MENU_FIRMWARE: usize = 6;
const MENU_STARTUP: usize = 7;
// Marks the settings window's "try this show" message: a show's bytes, or none to stop.
const TRY_SHOW_MESSAGE: usize = 0x4D42_5452;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
// Sent when Explorer restarts, which empties the notification area.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

/// Creates the tray's hidden window and adds the icon; runs on the overlay's thread.
pub fn create() -> Result<(), String> {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide(CLASS);
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(window_proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        if RegisterClassW(&wc) == 0 {
            return Err("Tray: could not register the window class.".into());
        }
        // A plain hidden window: the overlay's can't take focus, which the menu needs.
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            return Err("Tray: could not create the window.".into());
        }
        WINDOW.store(window as isize, Ordering::Release);
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            Ordering::Relaxed,
        );
        add(window);
    }
    Ok(())
}

/// Takes the icon away; without this it stays until the mouse passes over it.
pub fn remove() {
    let window = WINDOW.load(Ordering::Acquire) as HWND;
    if !window.is_null() {
        unsafe { Shell_NotifyIconW(NIM_DELETE, &icon_data(window)) };
    }
}

fn add(window: HWND) {
    let mut data = icon_data(window);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = WM_TRAY;
    data.hIcon = load_icon();
    let tip = wide("MiniBoard");
    data.szTip[..tip.len()].copy_from_slice(&tip);
    if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0 {
        // Early in sign-in the taskbar may not exist yet; TaskbarCreated adds it later.
        log::info("Tray: the taskbar isn't ready; the icon appears when it is.");
    }
}

fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = window;
    data.uID = ICON_ID;
    data
}

fn load_icon() -> HICON {
    unsafe {
        LoadImageW(
            GetModuleHandleW(null()),
            ICON_RESOURCE as *const u16,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        )
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_COPYDATA {
        let data = unsafe { &*(lparam as *const COPYDATASTRUCT) };
        if data.dwData != TRY_SHOW_MESSAGE {
            return 0;
        }
        let bytes: &[u8] = if data.lpData.is_null() {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(data.lpData.cast(), data.cbData as usize) }
        };
        controller::request_try(bytes.try_into().ok());
        return 1;
    }
    if msg == WM_TRAY {
        match lparam as u32 {
            WM_LBUTTONUP => controller::request_layer_view(),
            WM_RBUTTONUP => menu(window),
            _ => {}
        }
        return 0;
    }
    let taskbar_created = TASKBAR_CREATED.load(Ordering::Relaxed);
    if taskbar_created != 0 && msg == taskbar_created {
        add(window);
        return 0;
    }
    unsafe { DefWindowProcW(window, msg, wparam, lparam) }
}

/// Asks the running copy to play `show` on the board, or to stop with None. Fails when
/// MiniBoard isn't running.
pub fn send_try(show: Option<&[u8; SHOW_SIZE]>) -> Result<(), String> {
    let class = wide(CLASS);
    let window = unsafe { FindWindowW(class.as_ptr(), null()) };
    if window.is_null() {
        return Err(
            "MiniBoard isn't running, so the board can't play it. Start MiniBoard first.".into(),
        );
    }
    let data = COPYDATASTRUCT {
        dwData: TRY_SHOW_MESSAGE,
        cbData: show.map_or(0, |s| s.len() as u32),
        lpData: show.map_or(null_mut(), |s| s.as_ptr() as *mut _),
    };
    unsafe { SendMessageW(window, WM_COPYDATA, 0, &data as *const _ as LPARAM) };
    Ok(())
}

/// The settings window runs as its own process, so the tray copy stays small.
/// `page` is an extra argument such as "firmware".
pub fn open_settings_window(page: Option<&str>) {
    let started = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe)
            .arg("settings")
            .args(page)
            .spawn()
    });
    if let Err(e) = started {
        log::error(&format!("Tray: could not open the settings window ({e})."));
    }
}

fn menu(window: HWND) {
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, MENU_LAYER, wide("Show layer").as_ptr());
        AppendMenuW(menu, MF_STRING, MENU_SETTINGS, wide("Settings…").as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_SETTINGS_FILE,
            wide("Edit settings file").as_ptr(),
        );
        AppendMenuW(menu, MF_STRING, MENU_LOG, wide("Open log").as_ptr());
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_FIRMWARE,
            wide("Flash firmware…").as_ptr(),
        );
        let startup_flags = if startup::enabled() {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        };
        AppendMenuW(
            menu,
            startup_flags,
            MENU_STARTUP,
            wide("Start with Windows").as_ptr(),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, MENU_QUIT, wide("Quit").as_ptr());
        SetMenuDefaultItem(menu, MENU_LAYER as u32, 0);
        let mut point = POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        // Without this the menu stays open when clicking elsewhere.
        SetForegroundWindow(window);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            window,
            null(),
        );
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        chosen as usize
    };
    match chosen {
        MENU_LAYER => controller::request_layer_view(),
        MENU_SETTINGS => open_settings_window(None),
        MENU_SETTINGS_FILE => actions::open_text(&config::path()),
        MENU_FIRMWARE => open_settings_window(Some("firmware")),
        MENU_LOG => actions::open_text(&log::path()),
        MENU_STARTUP => {
            if let Err(e) = startup::set(!startup::enabled()) {
                log::error(&e);
            }
        }
        MENU_QUIT => overlay::close(),
        _ => {}
    }
}
