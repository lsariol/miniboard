//! The click-through box on the main monitor that shows the layer and what each button does.

use std::cell::{Cell, RefCell};
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DT_WORDBREAK, DeleteDC, DeleteObject, DrawTextW, EndPaint, GetDC, GetMonitorInfoW,
    GetStockObject, HDC, HFONT, InvalidateRect, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT, ReleaseDC, RoundRect, SRCCOPY,
    SelectObject, SetBkMode, SetTextColor, SetWindowRgn, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
    SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW, GetClientRect, GetMessageW,
    HTTRANSPARENT, HWND_TOPMOST, KillTimer, LWA_ALPHA, MSG, PostMessageW, PostQuitMessage,
    RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetLayeredWindowAttributes,
    SetTimer, SetWindowPos, ShowWindow, TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY,
    WM_NCHITTEST, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::actions::wide;
use crate::board::{BUTTON_COUNT, Rgb};

const CLASS: &str = "MiniBoardOverlay";
const WM_SHOW_VIEW: u32 = WM_APP + 1;
const HIDE_TIMER: usize = 1;
const FADE_TIMER: usize = 2;
const OPACITY: u8 = 250;
const FADE_STEP: u8 = 30;

// Sizes at 100% display scaling.
const WIDTH: f32 = 300.0;
const PAD: f32 = 12.0;
const HEADER: f32 = 34.0;
const GAP: f32 = 6.0;
const CELL_HEIGHT: f32 = 54.0;
const MARGIN: f32 = 16.0;
const RADIUS: f32 = 10.0;

const BACKGROUND: Rgb = [28, 28, 32];
const CELL: Rgb = [50, 50, 58];
const EMPTY_CELL: Rgb = [38, 38, 44];
const TEXT: Rgb = [235, 235, 235];
const ERROR: Rgb = [255, 80, 80];

pub enum View {
    /// A layer or number mode: a title and one label per button.
    Grid {
        title: String,
        accent: Rgb,
        cells: [String; BUTTON_COUNT],
    },
    /// A problem to report, such as a settings error.
    Message { title: String, body: String },
}

struct Shown {
    view: View,
    scale: f32,
}

static PENDING: Mutex<Option<(View, Duration)>> = Mutex::new(None);
static WINDOW: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
    static ALPHA: Cell<u8> = const { Cell::new(0) };
}

/// Shows a view for `duration`, then fades it out. Callable from any thread.
pub fn show(view: View, duration: Duration) {
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some((view, duration));
    let window = WINDOW.load(Ordering::Acquire) as HWND;
    if !window.is_null() {
        unsafe { PostMessageW(window, WM_SHOW_VIEW, 0, 0) };
    }
}

/// Creates the hidden overlay window on this thread, which must then run `message_loop`.
pub fn create() -> Result<(), String> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let class = wide(CLASS);
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(window_proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        if RegisterClassW(&wc) == 0 {
            return Err("Overlay: could not register the window class.".into());
        }
        let title = wide("MiniBoard");
        let window = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            10,
            10,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            return Err("Overlay: could not create the window.".into());
        }
        WINDOW.store(window as isize, Ordering::Release);
    }
    Ok(())
}

/// Runs until the overlay window is closed, by `miniboard quit` for example.
pub fn message_loop() {
    unsafe {
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Closes this copy's window, which ends `message_loop`.
pub fn close() {
    let window = WINDOW.load(Ordering::Acquire) as HWND;
    if !window.is_null() {
        unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
    }
}

/// Asks a running copy to quit; false when none is running.
pub fn quit_running() -> bool {
    let class = wide(CLASS);
    let window = unsafe { FindWindowW(class.as_ptr(), null()) };
    if window.is_null() {
        return false;
    }
    unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
    true
}

unsafe extern "system" fn window_proc(
    window: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SHOW_VIEW => {
            let pending = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some((view, duration)) = pending {
                present(window, view, duration);
            }
            0
        }
        WM_TIMER => {
            match wparam {
                HIDE_TIMER => unsafe {
                    KillTimer(window, HIDE_TIMER);
                    SetTimer(window, FADE_TIMER, 16, None);
                },
                FADE_TIMER => fade_step(window),
                _ => {}
            }
            0
        }
        WM_PAINT => {
            paint(window);
            0
        }
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(window, msg, wparam, lparam) },
    }
}

fn present(window: HWND, view: View, duration: Duration) {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let scale = dpi_x as f32 / 96.0;
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let work = info.rcWork;

        let px = |v: f32| (v * scale).round() as i32;
        let width = px(WIDTH);
        let height = match &view {
            View::Grid { .. } => px(PAD * 2.0 + HEADER + CELL_HEIGHT * 3.0 + GAP * 2.0),
            View::Message { body, .. } => {
                px(PAD * 2.0 + HEADER) + measure_body(window, body, scale)
            }
        };
        SetWindowPos(
            window,
            HWND_TOPMOST,
            work.right - width - px(MARGIN),
            work.top + px(MARGIN),
            width,
            height,
            SWP_NOACTIVATE,
        );
        SetWindowRgn(
            window,
            CreateRoundRectRgn(
                0,
                0,
                width + 1,
                height + 1,
                px(RADIUS * 2.0),
                px(RADIUS * 2.0),
            ),
            1,
        );

        SHOWN.with(|s| *s.borrow_mut() = Some(Shown { view, scale }));
        KillTimer(window, FADE_TIMER);
        ALPHA.with(|a| a.set(OPACITY));
        SetLayeredWindowAttributes(window, 0, OPACITY, LWA_ALPHA);
        ShowWindow(window, SW_SHOWNOACTIVATE);
        InvalidateRect(window, null(), 0);
        SetTimer(
            window,
            HIDE_TIMER,
            duration.as_millis().min(u32::MAX as u128) as u32,
            None,
        );
    }
}

fn fade_step(window: HWND) {
    let alpha = ALPHA.with(|a| {
        let next = a.get().saturating_sub(FADE_STEP);
        a.set(next);
        next
    });
    unsafe {
        if alpha == 0 {
            KillTimer(window, FADE_TIMER);
            ShowWindow(window, SW_HIDE);
        } else {
            SetLayeredWindowAttributes(window, 0, alpha, LWA_ALPHA);
        }
    }
}

/// Height of a message body once wrapped to the box's width, capped so the box stays small.
fn measure_body(window: HWND, body: &str, scale: f32) -> i32 {
    let px = |v: f32| (v * scale).round() as i32;
    unsafe {
        let dc = GetDC(window);
        let font = font(px(12.5), 400);
        let old = SelectObject(dc, font);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: px(WIDTH - PAD * 2.0),
            bottom: 0,
        };
        draw_text(
            dc,
            body,
            &mut rect,
            DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT,
        );
        SelectObject(dc, old);
        DeleteObject(font);
        ReleaseDC(window, dc);
        rect.bottom.min(px(400.0))
    }
}

fn paint(window: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = zeroed();
        let dc = BeginPaint(window, &mut ps);
        let mut client: RECT = zeroed();
        GetClientRect(window, &mut client);
        // Draw off-screen first so the box never flickers.
        let mem = CreateCompatibleDC(dc);
        let bitmap = CreateCompatibleBitmap(dc, client.right, client.bottom);
        let old = SelectObject(mem, bitmap);
        fill_rect(mem, &client, BACKGROUND, 0);
        SHOWN.with(|s| {
            if let Some(shown) = &*s.borrow() {
                draw(mem, &shown.view, shown.scale);
            }
        });
        BitBlt(dc, 0, 0, client.right, client.bottom, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bitmap);
        DeleteDC(mem);
        EndPaint(window, &ps);
    }
}

fn draw(dc: HDC, view: &View, scale: f32) {
    let px = |v: f32| (v * scale).round() as i32;
    unsafe {
        SetBkMode(dc, TRANSPARENT as _);
        let title_font = font(px(15.0), 600);
        let cell_font = font(px(12.5), 400);
        let old = SelectObject(dc, title_font);

        let (title, accent) = match view {
            View::Grid { title, accent, .. } => (title.as_str(), *accent),
            View::Message { title, .. } => (title.as_str(), ERROR),
        };
        // The title row sits above the grid, leaving a small gap.
        let (band_top, band_bottom) = (px(PAD), px(PAD + HEADER - 8.0));
        let swatch = px(12.0);
        let swatch_top = (band_top + band_bottom - swatch) / 2;
        fill_rect(
            dc,
            &RECT {
                left: px(PAD),
                top: swatch_top,
                right: px(PAD) + swatch,
                bottom: swatch_top + swatch,
            },
            accent,
            px(3.0),
        );
        SetTextColor(dc, colorref(TEXT));
        let mut title_rect = RECT {
            left: px(PAD) + swatch + px(10.0),
            top: band_top,
            right: px(WIDTH - PAD),
            bottom: band_bottom,
        };
        draw_text(
            dc,
            title,
            &mut title_rect,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );

        SelectObject(dc, cell_font);
        match view {
            View::Grid { accent, cells, .. } => {
                let cell_width = (WIDTH - PAD * 2.0 - GAP * 2.0) / 3.0;
                for (i, label) in cells.iter().enumerate() {
                    let (row, col) = ((i / 3) as f32, (i % 3) as f32);
                    let left = PAD + col * (cell_width + GAP);
                    let top = PAD + HEADER + row * (CELL_HEIGHT + GAP);
                    let rect = RECT {
                        left: px(left),
                        top: px(top),
                        right: px(left + cell_width),
                        bottom: px(top + CELL_HEIGHT),
                    };
                    let fill = if i == 0 {
                        blend(*accent, BACKGROUND, 0.45)
                    } else if label.is_empty() {
                        EMPTY_CELL
                    } else {
                        CELL
                    };
                    fill_rect(dc, &rect, fill, px(6.0));
                    let inner = RECT {
                        left: rect.left + px(5.0),
                        top: rect.top + px(4.0),
                        right: rect.right - px(5.0),
                        bottom: rect.bottom - px(4.0),
                    };
                    draw_centered(dc, label, inner);
                }
            }
            View::Message { body, .. } => {
                let mut rect = RECT {
                    left: px(PAD),
                    top: px(PAD + HEADER),
                    right: px(WIDTH - PAD),
                    bottom: px(PAD + HEADER + 400.0),
                };
                draw_text(dc, body, &mut rect, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
            }
        }

        SelectObject(dc, old);
        DeleteObject(title_font);
        DeleteObject(cell_font);
    }
}

/// Draws wrapped text centred both ways inside `area`.
fn draw_centered(dc: HDC, text: &str, area: RECT) {
    let mut measured = RECT {
        bottom: area.top,
        ..area
    };
    draw_text(
        dc,
        text,
        &mut measured,
        DT_CENTER | DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT,
    );
    let height = (measured.bottom - measured.top).min(area.bottom - area.top);
    let top = area.top + (area.bottom - area.top - height) / 2;
    let mut rect = RECT {
        top,
        bottom: top + height,
        ..area
    };
    draw_text(
        dc,
        text,
        &mut rect,
        DT_CENTER | DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
}

fn draw_text(dc: HDC, text: &str, rect: &mut RECT, format: u32) {
    if text.is_empty() {
        // An empty Vec's pointer is not real memory, and DrawTextW reads it anyway.
        if format & DT_CALCRECT != 0 {
            rect.bottom = rect.top;
        }
        return;
    }
    let mut text = wide(text);
    let len = text.len() as i32 - 1;
    unsafe { DrawTextW(dc, text.as_mut_ptr(), len, rect, format) };
}

fn fill_rect(dc: HDC, rect: &RECT, color: Rgb, radius: i32) {
    unsafe {
        let brush = CreateSolidBrush(colorref(color));
        let old_brush = SelectObject(dc, brush);
        let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
        RoundRect(
            dc,
            rect.left,
            rect.top,
            rect.right + 1,
            rect.bottom + 1,
            radius * 2,
            radius * 2,
        );
        SelectObject(dc, old_pen);
        SelectObject(dc, old_brush);
        DeleteObject(brush);
    }
}

fn font(height: i32, weight: i32) -> HFONT {
    let face = wide("Segoe UI");
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            OUT_DEFAULT_PRECIS as _,
            CLIP_DEFAULT_PRECIS as _,
            CLEARTYPE_QUALITY as _,
            DEFAULT_PITCH as _,
            face.as_ptr(),
        )
    }
}

fn blend(a: Rgb, b: Rgb, amount: f32) -> Rgb {
    let mix = |x: u8, y: u8| (x as f32 * amount + y as f32 * (1.0 - amount)).round() as u8;
    [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2])]
}

fn colorref(c: Rgb) -> u32 {
    c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16
}
