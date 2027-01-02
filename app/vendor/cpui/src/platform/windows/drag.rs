//! Dragging text or files out of a window to another program, with OLE: the drag runs in the
//! system's own loop until the button is released.

use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{
    DATA_S_SAMEFORMATETC, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS,
    DV_E_FORMATETC, DV_E_TYMED, E_NOTIMPL, E_OUTOFMEMORY, POINT, S_OK, SIZE,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, IAdviseSink, IDataObject,
    IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{
    CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, DoDragDrop,
    IDropSource, IDropSource_Impl,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{
    CLSID_DragDropHelper, IDragSourceHelper, SHCreateDataObject, SHCreateStdEnumFmtEtc, SHDRAGIMAGE,
};
use windows::core::{BOOL, implement};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, PostMessageW,
    PostQuitMessage, QS_ALLINPUT, TranslateMessage, WM_APP, WM_NCDESTROY, WM_QUIT,
};
use winit::window::Window;

use super::drop::format;
use crate::drag_out::{DragEnd, DragImage, DragOut, Later};

/// What a drag carries, in the formats of the clipboard.
#[implement(IDataObject)]
struct Data {
    /// The text as UTF-16 with a NUL at its end and `\r\n` for line breaks.
    text: Option<Vec<u8>>,
    /// The files, made when a program first asks for them if they were not given.
    files: Files,
}

/// The files of a drag: a `DROPFILES` header and the paths as UTF-16, each ended by a NUL, and
/// one more at the end.
struct Files {
    now: Vec<PathBuf>,
    later: Option<Later>,
    bytes: OnceLock<Option<Vec<u8>>>,
}

impl Files {
    /// Whether there are files to offer, before their paths are known.
    fn any(&self) -> bool {
        !self.now.is_empty() || self.later.as_ref().is_some_and(|later| later.count() > 0)
    }

    fn bytes(&self) -> Option<&[u8]> {
        if self.bytes.get().is_none() {
            let mut paths = self.now.clone();
            paths.extend(self.later.iter().flat_map(|later| later.paths(wait)));
            // A program that asked again while this waited has set them.
            let _ = self.bytes.set((!paths.is_empty()).then(|| drop_files(&paths)));
        }
        self.bytes.get()?.as_deref()
    }
}

/// `paths` as a `DROPFILES` header and each as UTF-16 ended by a NUL, with one more at the end.
fn drop_files(paths: &[PathBuf]) -> Vec<u8> {
    const HEADER: u32 = 20;
    // `pFiles`, `pt` (two coordinates), `fNC` and `fWide`: wide characters.
    let mut bytes: Vec<u8> = [HEADER, 0, 0, 0, 1].into_iter().flat_map(u32::to_le_bytes).collect();
    for path in paths {
        let path = path.as_os_str();
        let units = std::os::windows::ffi::OsStrExt::encode_wide(path).chain([0]);
        bytes.extend(units.flat_map(u16::to_le_bytes));
    }
    bytes.extend([0, 0]);
    bytes
}

/// Handles the thread's next message, or waits a moment for one.
fn wait() {
    // SAFETY: a zeroed `MSG` is valid for the call to fill in, and it is dispatched only once
    // filled; no handles are waited for.
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        if PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) == 0 {
            MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 20, QS_ALLINPUT);
        } else if message.message == WM_QUIT {
            // Left for the loop that quits on it.
            PostQuitMessage(message.wParam as i32);
        } else {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

pub(super) fn data_object(out: &DragOut) -> IDataObject {
    let text = out
        .text
        .as_deref()
        .filter(|t| !t.is_empty())
        .and_then(crate::platform::windows_text);
    let files = Files {
        now: out.files.clone(),
        later: out.later.clone(),
        bytes: OnceLock::new(),
    };
    Data { text, files }.into()
}

impl Data {
    /// The bytes of a clipboard format.
    fn bytes(&self, format: u16) -> Option<&[u8]> {
        match format {
            f if f == CF_UNICODETEXT.0 => self.text.as_deref(),
            f if f == CF_HDROP.0 => self.files.bytes(),
            _ => None,
        }
    }

    /// Whether the format is carried, which does not make the files: a program asks as it passes
    /// over the window, long before it drops.
    fn carries(&self, format: u16) -> bool {
        match format {
            f if f == CF_UNICODETEXT.0 => self.text.is_some(),
            f if f == CF_HDROP.0 => self.files.any(),
            _ => false,
        }
    }

    fn formats(&self) -> Vec<FORMATETC> {
        let formats = [
            (CF_HDROP.0, self.files.any()),
            (CF_UNICODETEXT.0, self.text.is_some()),
        ];
        formats.iter().filter(|(_, any)| *any).map(|(f, _)| format(*f)).collect()
    }
}

impl IDataObject_Impl for Data_Impl {
    fn GetData(&self, format: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        // SAFETY: the system passes a valid format.
        let format = unsafe { &*format };
        let Some(bytes) = self.bytes(format.cfFormat) else {
            return Err(DV_E_FORMATETC.into());
        };
        if format.tymed & TYMED_HGLOBAL.0 as u32 == 0 {
            return Err(DV_E_TYMED.into());
        }
        let mut global = super::global_bytes(bytes).ok_or(E_OUTOFMEMORY)?;
        // The receiver now owns the block and releases it through `ReleaseStgMedium`.
        Ok(STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 {
                hGlobal: std::mem::take(&mut *global),
            },
            pUnkForRelease: ManuallyDrop::new(None),
        })
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, format: *const FORMATETC) -> windows::core::HRESULT {
        // SAFETY: the system passes a valid format.
        let format = unsafe { &*format };
        if !self.carries(format.cfFormat) || format.dwAspect != DVASPECT_CONTENT.0 {
            DV_E_FORMATETC
        } else if format.tymed & TYMED_HGLOBAL.0 as u32 == 0 {
            DV_E_TYMED
        } else {
            S_OK
        }
    }

    fn GetCanonicalFormatEtc(
        &self,
        _: *const FORMATETC,
        out: *mut FORMATETC,
    ) -> windows::core::HRESULT {
        // SAFETY: the system passes a valid place for the format.
        unsafe { (*out).ptd = std::ptr::null_mut() };
        DATA_S_SAMEFORMATETC
    }

    fn SetData(
        &self,
        _: *const FORMATETC,
        _: *const STGMEDIUM,
        _: BOOL,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, direction: u32) -> windows::core::Result<IEnumFORMATETC> {
        // Only to get, not to set.
        if direction != 1 {
            return Err(E_NOTIMPL.into());
        }
        // SAFETY: the formats are plain values, copied by the call.
        unsafe { SHCreateStdEnumFmtEtc(&self.formats()) }
    }

    fn DAdvise(
        &self,
        _: *const FORMATETC,
        _: u32,
        _: windows::core::Ref<'_, IAdviseSink>,
    ) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn DUnadvise(&self, _: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
        Err(E_NOTIMPL.into())
    }
}

/// Ends the drag as the system's own programs do: a drop when the button is released, and a
/// cancel on Escape.
#[implement(IDropSource)]
struct Source;

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> windows::core::HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if keys.0 & MK_LBUTTON.0 == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _: DROPEFFECT) -> windows::core::HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Gives the system `image` to show beside the pointer, through the shell's drag helper. The
/// drag works without it.
fn show_image(image: &DragImage, data: &IDataObject) {
    let (width, height) = (image.width as i32, image.height as i32);
    let header = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        // Negative: the rows run from the top.
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let info = BITMAPINFO {
        bmiHeader: header,
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: a 32-bit top-down section of the image's size, filled from `pixels`, which have the
    // same count; on success the helper owns the bitmap, otherwise it is deleted here.
    unsafe {
        let Ok(bitmap) = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            return;
        };
        if bits.is_null() {
            let _ = DeleteObject(bitmap.into());
            return;
        }
        std::ptr::copy_nonoverlapping(
            image.pixels.as_ptr(),
            bits.cast::<u32>(),
            image.pixels.len(),
        );
        let shown = CoCreateInstance::<_, IDragSourceHelper>(
            &CLSID_DragDropHelper,
            None,
            CLSCTX_INPROC_SERVER,
        )
        .and_then(|helper| {
            let drag = SHDRAGIMAGE {
                sizeDragImage: SIZE {
                    cx: width,
                    cy: height,
                },
                // The pointer is at the middle of the picture.
                ptOffset: POINT {
                    x: width / 2,
                    y: height / 2,
                },
                hbmpDragImage: bitmap,
                // No color key: the picture has alpha.
                crColorKey: windows::Win32::Foundation::COLORREF(0xFFFF_FFFF),
            };
            helper.InitializeFromBitmap(&drag, data)
        });
        if shown.is_err() {
            let _ = DeleteObject(bitmap.into());
        }
    }
}

/// What runs when a drag ends.
type Done = Box<dyn FnOnce(DragEnd)>;

thread_local! {
    /// The drag that waits for its message to start it.
    static NEXT: RefCell<Option<(DragOut, Option<DragImage>, Done)>> = const { RefCell::new(None) };
}

/// Whether the system's loop of a drag runs.
pub(super) static DRAGGING: AtomicBool = AtomicBool::new(false);

/// The window subclass that starts a drag, and the message that does.
const SUBCLASS: usize = 0x6370_7564;
const START: u32 = WM_APP + 0x637;

/// Drags `out` from `window`, and calls `done` when the drag ends. It starts from a message the
/// window posts to itself: the system's loop of the drag then runs outside the handling of the
/// window's event, and the window goes on painting.
pub(crate) fn drag_out(
    window: &Window,
    out: &DragOut,
    image: Option<DragImage>,
    done: Done,
) -> bool {
    let Some(hwnd) = super::hwnd(window) else {
        return false;
    };
    if NEXT.with_borrow(Option::is_some) {
        return false;
    }
    // SAFETY: the window is live and of this thread; the subclass holds no data.
    if unsafe { SetWindowSubclass(hwnd, Some(start), SUBCLASS, 0) } == 0 {
        return false;
    }
    NEXT.set(Some((out.clone(), image, done)));
    // SAFETY: as above.
    let posted = unsafe { PostMessageW(hwnd, START, 0, 0) } != 0;
    if !posted {
        NEXT.set(None);
    }
    posted
}

unsafe extern "system" fn start(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == START || message == WM_NCDESTROY {
        // SAFETY: the subclass being run, on its own window.
        unsafe { RemoveWindowSubclass(hwnd, Some(start), SUBCLASS) };
        let next = NEXT.take();
        if message == START {
            if let Some((out, image, done)) = next {
                done(run(&out, image.as_ref()));
            }
            return 0;
        }
    }
    // SAFETY: the message passes to the window's next procedure.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

/// Drags `out` until the button is released, and returns how it ended.
fn run(out: &DragOut, image: Option<&DragImage>) -> DragEnd {
    if !super::drop::init_ole() {
        return DragEnd::Cancelled;
    }
    let inner = data_object(out);
    // The shell's data object around ours takes the extra formats the drag helper stores in it.
    // SAFETY: `inner` is a valid data object; no items are given.
    let wrapped = unsafe { SHCreateDataObject(None, None, &inner) }
        .unwrap_or_else(|_: windows::core::Error| inner.clone());
    if let Some(image) = image {
        show_image(image, &wrapped);
    }
    let source: IDropSource = Source.into();
    let mut effect = DROPEFFECT_NONE;
    DRAGGING.store(true, Ordering::Relaxed);
    // SAFETY: valid objects and a valid place for the effect, which the call fills in.
    let result = unsafe { DoDragDrop(&wrapped, &source, DROPEFFECT_COPY, &mut effect) };
    DRAGGING.store(false, Ordering::Relaxed);
    match result == DRAGDROP_S_DROP && effect.0 & DROPEFFECT_COPY.0 != 0 {
        true => DragEnd::Dropped,
        false => DragEnd::Cancelled,
    }
}

#[cfg(test)]
mod tests;
