//! A window that keeps alpha is shown from a bitmap the size of its content, which must cover all
//! of the window.
//!
//! The system makes a maximized window larger than the screen by the frame its style asks for,
//! and winit gives the content less than that. So this keeps such a window within the work area
//! and gives all of it to the content.

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, IntersectRect, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetWindowLongW, GetWindowRect, IsZoomed, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE,
    WINDOWPOS, WM_NCCALCSIZE, WM_NCDESTROY, WM_WINDOWPOSCHANGING, WS_CAPTION,
};
use winit::window::Window;

use super::{frame, hwnd};

/// Tells this subclass of a window from others.
const SUBCLASS: usize = 0x6370_7561;

/// Keeps the content of `window`, which keeps alpha, as large as the window.
pub(crate) fn cover_window(window: &Window) {
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `hwnd` is a live window of this thread, the subclass keeps no data of its own, and
    // `r` is a valid out parameter.
    let maximized = unsafe {
        SetWindowSubclass(hwnd, Some(subclass), SUBCLASS, 0);
        IsZoomed(hwnd) != 0 && GetWindowRect(hwnd, &mut r) != 0
    };
    if maximized {
        // One that opens maximized is placed anew.
        frame::set_pos(hwnd, r, SWP_FRAMECHANGED);
    }
}

/// The part of `r` in the work area of the screen it is on, short of a taskbar that hides itself.
fn within_work_area(r: RECT) -> Option<RECT> {
    // SAFETY: all zeros is a valid `MONITORINFO`, plain integers.
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<MONITORINFO>() as u32;
    let mut inside = r;
    // SAFETY: the rectangles and `info`, which is sized for the call, live through the calls, and
    // a null monitor is refused.
    let found = unsafe {
        let monitor = MonitorFromRect(&r, MONITOR_DEFAULTTONULL);
        GetMonitorInfoW(monitor, &mut info) != 0
            && IntersectRect(&mut inside, &r, &info.rcWork) != 0
    };
    found.then(|| {
        frame::spare_hidden_taskbar(&mut inside);
        inside
    })
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: passes a message on down the subclass chain of `hwnd`, to winit's window procedure.
    let next = || unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    match message {
        // The client area stays the rectangle of the window.
        WM_NCCALCSIZE if wparam != 0 => 0,
        WM_WINDOWPOSCHANGING => {
            // The other procedures may still change the place.
            let result = next();
            // SAFETY: queries of a live window.
            let (style, zoomed) =
                unsafe { (GetWindowLongW(hwnd, GWL_STYLE) as u32, IsZoomed(hwnd) != 0) };
            // SAFETY: `lparam` is the position and size this message proposes.
            let pos = unsafe { &mut *(lparam as *mut WINDOWPOS) };
            // winit takes the caption off a window in full screen, which may be maximized too.
            let placed = zoomed
                && style & WS_CAPTION == WS_CAPTION
                && pos.flags & (SWP_NOMOVE | SWP_NOSIZE) == 0;
            let proposed = RECT {
                left: pos.x,
                top: pos.y,
                right: pos.x + pos.cx,
                bottom: pos.y + pos.cy,
            };
            if let Some(r) = placed.then(|| within_work_area(proposed)).flatten() {
                (pos.x, pos.y) = (r.left, r.top);
                (pos.cx, pos.cy) = (r.right - r.left, r.bottom - r.top);
            }
            result
        }
        WM_NCDESTROY => {
            // SAFETY: removes this subclass from `hwnd`.
            unsafe { RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS) };
            next()
        }
        _ => next(),
    }
}
