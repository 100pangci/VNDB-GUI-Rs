use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use windows::Win32::Foundation::POINTL;
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_NONE, IDropTarget,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};

use super::super::drag::data_object;
use super::{DropState, Shared, Target};
use crate::DragOut;

/// A window without a frame, whose client area starts where it does.
fn window() -> HWND {
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    // SAFETY: a plain window of a system class, destroyed by the caller.
    unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            100,
            50,
            200,
            100,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    }
}

#[test]
fn what_is_dragged_over_a_window_is_reported_where_it_is_and_taken_on_a_drop() {
    let handle = window();
    assert!(!handle.is_null());
    let redraws = Rc::new(Cell::new(0));
    let counted = Rc::clone(&redraws);
    let shared = Rc::new(Shared {
        handle,
        scale: Box::new(|| 2.0),
        redraw: Box::new(move || counted.set(counted.get() + 1)),
        state: DropState::default(),
        kinds: Cell::default(),
    });
    let target: IDropTarget = Target(Rc::clone(&shared)).into();
    let data = data_object(&DragOut::text("a link\r\nsecond line"));
    let keys = MODIFIERKEYS_FLAGS(0);
    // The window's client area starts at (100, 50): a point 20 pixels in is 10 logical pixels.
    let at = POINTL { x: 120, y: 70 };
    let mut effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;

    // SAFETY: the target is ours, the data object is live and the effect is a valid pointer.
    unsafe { target.DragEnter(&data, keys, at, &mut effect) }.unwrap();
    assert_eq!(effect, DROPEFFECT_COPY, "taken as a copy, never a move");
    let drops = shared.state.take().unwrap();
    let hover = drops.hover.unwrap();
    assert_eq!((hover.kinds.files, hover.kinds.text), (false, true));
    assert_eq!(hover.at, (10.0, 10.0));
    assert!(redraws.get() > 0);

    let mut effect = DROPEFFECT_COPY;
    // SAFETY: as above.
    unsafe { target.Drop(&data, keys, at, &mut effect) }.unwrap();
    assert_eq!(effect, DROPEFFECT_COPY);
    let drops = shared.state.take().unwrap();
    assert_eq!(drops.hover, None);
    assert_eq!(drops.text.as_deref(), Some("a link\nsecond line"));
    assert_eq!(drops.at, Some((10.0, 10.0)));

    // Files come as paths.
    let paths = [
        PathBuf::from(r"C:\Temp\a.txt"),
        PathBuf::from(r"C:\Temp\b.txt"),
    ];
    let files = data_object(&DragOut::files(&paths));
    let mut effect = DROPEFFECT_COPY;
    // SAFETY: as above.
    unsafe { target.DragEnter(&files, keys, at, &mut effect) }.unwrap();
    assert_eq!(
        shared.state.take().unwrap().hover.map(|h| (h.kinds.files, h.kinds.text)),
        Some((true, false))
    );
    // SAFETY: as above.
    unsafe { target.Drop(&files, keys, at, &mut effect) }.unwrap();
    assert_eq!(shared.state.take().unwrap().files, paths);

    // A source that does not allow a copy gets none.
    let mut effect: DROPEFFECT = DROPEFFECT_MOVE;
    // SAFETY: as above.
    unsafe { target.DragEnter(&data, keys, at, &mut effect) }.unwrap();
    assert_eq!(effect, DROPEFFECT_NONE);
    assert_eq!(shared.state.take().unwrap().hover, None);

    // SAFETY: the window made above.
    unsafe { DestroyWindow(handle) };
}
