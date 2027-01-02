//! Windows features winit lacks: clipboard text and images, file dialogs, the system appearance,
//! the taskbar badge, showing a window the pointer goes through, frames in step with the
//! desktop's composition, a touchpad's pans and pinches, the place the system suggests for a
//! window at a new scale, and, for a window without decorations, Snap Layouts on a maximize
//! button of the app's own and a sizing frame outside its content.

// Scope: this module and its children. Every `unsafe` block has a `// SAFETY:` comment.
#![allow(unsafe_code)] // Win32 clipboard, dialog, registry, taskbar and DWM APIs

mod alpha;
pub(crate) mod appearance;
pub(crate) mod badge;
mod caption;
mod drag;
mod drop;
mod file_dialog;
mod frame;
mod frame_clock;
mod ime;
mod rescale;
mod screens;
mod touchpad;

pub(crate) use alpha::cover_window;
pub(crate) use caption::set_maximize_button;
pub(crate) use drag::drag_out;
pub(crate) use drop::DropTarget;
pub(crate) use file_dialog::{raise as raise_file_dialog, show as show_file_dialog};
pub(crate) use frame::{keep_sizing_frame, request_inner_size, set_sizing_frame};
pub(crate) use frame_clock::FrameClock;
pub(crate) use ime::{cancel_composition, place_composition};
pub(crate) use rescale::follow as follow_suggested_place;
pub(crate) use screens::{watch as watch_screens, work_area};
pub(crate) use touchpad::Touchpad;
#[cfg(test)]
pub(crate) use touchpad::Tracker;

use windows::Win32::Foundation::HGLOBAL;
use windows::core::Owned;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::UI::Input::Touch::IsTouchWindow;
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, SetCurrentProcessExplicitAppUserModelID, SetWindowSubclass,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetMessageExtraInfo, LWA_ALPHA, MA_NOACTIVATE, MSG, SPI_GETWHEELSCROLLCHARS,
    SPI_GETWHEELSCROLLLINES, SYSTEM_PARAMETERS_INFO_ACTION, SetLayeredWindowAttributes,
    SystemParametersInfoW, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::clipboard::{ClipboardImage, dib_rgba, rgba_dib};

fn hwnd(window: &winit::window::Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}

/// Sets the process's `AppUserModelID`, by which the taskbar groups its windows.
pub(crate) fn set_app_id(id: &str) {
    let id: Vec<u16> = id.encode_utf16().chain([0]).collect();
    // SAFETY: `id` is NUL-terminated and outlives the call, which copies it.
    unsafe { SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
}

/// The flag of a mouse message that Control is held.
const MK_CONTROL: usize = 0x0008;

thread_local! {
    /// The last wheel message said Control was held.
    static WHEEL_CONTROL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Filters compatibility mouse messages only where winit receives the original touches.
pub(crate) fn filter_input(msg: *const std::ffi::c_void) -> bool {
    // SAFETY: winit passes the message it is about to handle, valid during the call.
    let msg = unsafe { &*msg.cast::<MSG>() };
    match msg.message {
        // A precision touchpad pinches as Control with the wheel, even without a Control key.
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => WHEEL_CONTROL.set(msg.wParam & MK_CONTROL != 0),
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN
        | WM_RBUTTONUP | WM_RBUTTONDBLCLK => {
            // Windows tags promoted mouse messages with MI_WP_SIGNATURE. Bit 7 distinguishes
            // touch from pen and the low seven bits identify the cursor.
            // SAFETY: this thread just removed the message from its queue. IsTouchWindow
            // accepts the message window and an optional flags output, unused here.
            return unsafe {
                GetMessageExtraInfo() as u32 & 0xFFFF_FF80 == 0xFF51_5780
                    && IsTouchWindow(msg.hwnd, std::ptr::null_mut()) != 0
            };
        }
        _ => {}
    }
    false
}

/// Whether the last wheel message said Control was held.
pub(crate) fn wheel_control() -> bool {
    WHEEL_CONTROL.get()
}

/// Keeps showing what `window` draws once it is a layered window, as winit makes one the
/// pointer goes through: the system shows such a window only after it is told how. Not for a
/// window that keeps alpha, which is shown from its own bitmap.
pub(crate) fn show_layered(window: &winit::window::Window) {
    let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) else {
        return;
    };
    // SAFETY: the handle is the live window's; full opacity for the whole window has no key.
    unsafe { SetLayeredWindowAttributes(handle.hwnd.get() as _, 0, 255, LWA_ALPHA) };
}

/// Keeps a press on `window` from activating it, so that the window it is a popup of keeps the
/// keyboard.
pub(crate) fn never_activate(window: &winit::window::Window) {
    const SUBCLASS: usize = 0x6370_7569_706f_7075;
    unsafe extern "system" fn subclass(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        if message == WM_MOUSEACTIVATE {
            return MA_NOACTIVATE as LRESULT;
        }
        // SAFETY: passes the message on as it came.
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }
    if let Some(hwnd) = hwnd(window) {
        // SAFETY: a live window of this thread; the procedure holds no data, and the window's
        // destruction removes it with the window.
        unsafe { SetWindowSubclass(hwnd, Some(subclass), SUBCLASS, 0) };
    }
}

/// Makes `parent` the owner of a window about to be created: the window stays above it, hides
/// while it is minimized, and is destroyed with it.
pub(crate) fn owned_by(
    attributes: winit::window::WindowAttributes,
    parent: &winit::window::Window,
) -> winit::window::WindowAttributes {
    use winit::platform::windows::WindowAttributesExtWindows;
    match parent.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => attributes.with_owner_window(handle.hwnd.get()),
        _ => attributes,
    }
}

/// NUL-terminated UTF-16 text.
const CF_UNICODETEXT: u32 = 13;
/// A device-independent bitmap.
const CF_DIB: u32 = 8;
/// A device-independent bitmap whose header keeps alpha.
const CF_DIBV5: u32 = 17;

/// Clipboard managers and others hold the clipboard briefly, so retry.
const OPEN_ATTEMPTS: u32 = 5;
const OPEN_RETRY: std::time::Duration = std::time::Duration::from_millis(5);

/// Runs `f` with the clipboard open; `None` if it stays busy.
fn with_clipboard<R>(owner: HWND, f: impl FnOnce() -> Option<R>) -> Option<R> {
    for attempt in 0..OPEN_ATTEMPTS {
        // SAFETY: owner is null for reads or a live window for writes. Close after any result.
        unsafe {
            if OpenClipboard(owner) != 0 {
                let result = f();
                CloseClipboard();
                return result;
            }
        }
        if attempt + 1 < OPEN_ATTEMPTS {
            std::thread::sleep(OPEN_RETRY);
        }
    }
    None
}

pub(crate) fn text() -> Option<String> {
    with_clipboard(std::ptr::null_mut(), || {
        // SAFETY: the clipboard is open; the valid handle is locked, read as UTF-16 up to a NUL
        // within `GlobalSize` (other programs may omit the NUL), then unlocked.
        unsafe {
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                return None;
            }
            let units = GlobalSize(handle) / 2;
            let data = GlobalLock(handle).cast::<u16>();
            if data.is_null() {
                return None;
            }
            let all = std::slice::from_raw_parts(data, units);
            let len = all.iter().position(|&c| c == 0).unwrap_or(units);
            let text = String::from_utf16_lossy(&all[..len]);
            GlobalUnlock(handle);
            Some(text)
        }
    })
}

/// Both OLE and the clipboard take ownership of movable global memory.
fn global_bytes(bytes: &[u8]) -> Option<Owned<HGLOBAL>> {
    // SAFETY: the allocation belongs to the guard until ownership transfers. It is locked for
    // the copy, within its size, and freed on any failure, including a failed lock.
    unsafe {
        let memory = Owned::new(HGLOBAL(GlobalAlloc(GMEM_MOVEABLE, bytes.len())));
        if memory.is_invalid() {
            return None;
        }
        let data = GlobalLock(memory.0).cast::<u8>();
        if data.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
        GlobalUnlock(memory.0);
        Some(memory)
    }
}

/// Prepare all representations before opening the clipboard. A failed allocation must not
/// erase the previous contents. Emptying the clipboard makes `owner` its owner.
fn replace_clipboard<const N: usize>(owner: HWND, formats: [(u32, &[u8]); N]) -> bool {
    let prepared = formats.map(|(format, bytes)| {
        if format == 0 || bytes.is_empty() {
            return None;
        }
        Some((format, global_bytes(bytes)?))
    });
    if prepared.iter().all(Option::is_none) {
        return false;
    }
    with_clipboard(owner, || {
        // SAFETY: the clipboard is open for this window.
        if unsafe { EmptyClipboard() } == 0 {
            return None;
        }
        let mut written = false;
        for (format, memory) in prepared.into_iter().flatten() {
            // SAFETY: the unlocked block belongs to us until the system accepts it.
            if !unsafe { SetClipboardData(format, memory.0) }.is_null() {
                std::mem::forget(memory);
                written = true;
            }
        }
        Some(written)
    })
    .unwrap_or(false)
}

pub(crate) fn set_text(window: &winit::window::Window, text: &str) -> bool {
    let Some(owner) = hwnd(window) else {
        return false;
    };
    let Some(bytes) = super::windows_text(text) else {
        return false;
    };
    replace_clipboard(owner, [(CF_UNICODETEXT, &bytes)])
}

/// Copies an image: as the PNG that browsers and other programs read first, and as a bitmap with
/// alpha, which the system turns into the other bitmap forms for programs that read only those.
pub(crate) fn set_image(window: &winit::window::Window, image: &ClipboardImage) {
    let Some(owner) = hwnd(window) else {
        return;
    };
    let name: Vec<u16> = "PNG".encode_utf16().chain([0]).collect();
    // SAFETY: a NUL-terminated name, copied by the call; registering a known name returns its id.
    let png = unsafe { RegisterClipboardFormatW(name.as_ptr()) };
    let dib = crate::ui::png_rgba(image.png()).ok().map(|(w, h, rgba)| rgba_dib(w, h, &rgba));
    replace_clipboard(
        owner,
        [
            (png, image.png()),
            (CF_DIBV5, dib.as_deref().unwrap_or_default()),
        ],
    );
}

/// The clipboard's image: the PNG that browsers and other programs add, else the bitmap the
/// system makes of any image, encoded once the clipboard is closed again.
pub(crate) fn image() -> Option<ClipboardImage> {
    let name: Vec<u16> = "PNG".encode_utf16().chain([0]).collect();
    // SAFETY: a NUL-terminated name, copied by the call; registering a known name returns its id.
    let png = unsafe { RegisterClipboardFormatW(name.as_ptr()) };
    enum Read {
        Png(ClipboardImage),
        Pixels(u32, u32, Vec<u8>),
    }
    let read = with_clipboard(std::ptr::null_mut(), || {
        let file = (png != 0).then(|| data(png)).flatten();
        if let Some(image) = file.and_then(ClipboardImage::from_png) {
            return Some(Read::Png(image));
        }
        // The system makes each of these from the other; the first keeps alpha.
        let pixels = [CF_DIBV5, CF_DIB].into_iter().find_map(|format| dib_rgba(&data(format)?));
        pixels.map(|(width, height, rgba)| Read::Pixels(width, height, rgba))
    })?;
    match read {
        Read::Png(image) => Some(image),
        Read::Pixels(width, height, rgba) => ClipboardImage::from_rgba(width, height, rgba),
    }
}

/// Copies the clipboard's data in `format`, which must be in global memory; `None` if absent.
fn data(format: u32) -> Option<Vec<u8>> {
    // SAFETY: the clipboard is open; the valid handle is locked, read within `GlobalSize` and
    // unlocked.
    unsafe {
        let handle = GetClipboardData(format);
        if handle.is_null() {
            return None;
        }
        let size = GlobalSize(handle);
        let bytes = GlobalLock(handle).cast::<u8>();
        if bytes.is_null() {
            return None;
        }
        let copy = std::slice::from_raw_parts(bytes, size).to_vec();
        GlobalUnlock(handle);
        Some(copy)
    }
}

/// Characters a wheel notch scrolls across and lines it scrolls down, as the user set them, read
/// at each notch so that a change applies at once; `None` for a page.
pub(crate) fn wheel_scroll() -> (Option<f32>, Option<f32>) {
    /// What the setting is to scroll a page.
    const PAGE: u32 = u32::MAX;
    let get = |action: SYSTEM_PARAMETERS_INFO_ACTION| {
        let mut value: u32 = 3;
        // SAFETY: these actions write one UINT to `value`; on failure it keeps the default.
        if unsafe { SystemParametersInfoW(action, 0, (&raw mut value).cast(), 0) } == 0 {
            value = 3;
        }
        (value != PAGE).then_some(value as f32)
    };
    (get(SPI_GETWHEELSCROLLCHARS), get(SPI_GETWHEELSCROLLLINES))
}
