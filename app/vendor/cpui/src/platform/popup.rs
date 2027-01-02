//! Windows for popups that reach past their window: above it, and never taking the keyboard.

use cpui_render::Rect;
use winit::window::{Window, WindowAttributes};

/// The work area of the screen `window` is on, in physical pixels from the top left corner of its
/// content; `None` where a window cannot be placed on the screen, as on Wayland.
pub(crate) fn screen_around(window: &Window) -> Option<Rect> {
    if super::MOBILE || cfg!(target_arch = "wasm32") {
        return None;
    }
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    if super::linux::is_wayland(window) {
        return None;
    }
    let content = window.inner_position().ok()?;
    let monitor = window.current_monitor()?;
    let bounds = super::screens::bounds(&monitor);
    let area = super::work_areas(window)(&monitor, bounds);
    let (x, y) = (area.x - content.x as f32, area.y - content.y as f32);
    Some(Rect::new(x, y, area.w, area.h))
}

/// Whether popup windows can show their alpha, and with it shadows: not on an X11 desktop
/// without a compositor.
pub(crate) fn shows_alpha() -> bool {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    return super::linux::composited();
    #[cfg(not(all(unix, not(any(target_vendor = "apple", target_os = "android")))))]
    true
}

/// `attributes` as those of a popup window of `host`, before it is created.
#[cfg_attr(not(windows), allow(unused_variables))]
pub(crate) fn attributes(attributes: WindowAttributes, host: &Window) -> WindowAttributes {
    #[cfg(windows)]
    let attributes = {
        use winit::platform::windows::WindowAttributesExtWindows;
        super::windows::owned_by(attributes.with_skip_taskbar(true), host)
    };
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    let attributes = {
        use winit::platform::x11::{WindowAttributesExtX11, WindowType};
        // The window manager leaves such a window where it is put, and never focuses it.
        let attributes = attributes.with_override_redirect(true);
        attributes.with_x11_window_type(vec![WindowType::PopupMenu])
    };
    attributes
}

/// Keeps a popup window just created from taking the keyboard when it is shown or pressed.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(unused_variables))]
pub(crate) fn created(window: &Window) {
    #[cfg(target_os = "macos")]
    super::apple::make_popup(window);
    #[cfg(windows)]
    super::windows::never_activate(window);
}
