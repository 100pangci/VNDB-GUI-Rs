//! Text the macOS input method commits without composing it: on a key press, or outside one, as
//! from the emoji picker.

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;

use objc2::encode::{Encode, Encoding};
use objc2::ffi;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{class, msg_send, sel};
use winit::event::{ElementState, KeyEvent};
use winit::keyboard::Key;
use winit::window::Window;

use super::{ns_view, try_rust_string};

#[repr(C)]
#[derive(Clone, Copy)]
struct NSRange {
    location: usize,
    length: usize,
}

// SAFETY: matches Foundation's `NSRange`: two `NSUInteger`s, `#[repr(C)]`, same order.
unsafe impl Encode for NSRange {
    const ENCODING: Encoding = Encoding::Struct("_NSRange", &[usize::ENCODING, usize::ENCODING]);
}

type InsertText = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, NSRange);
type KeyDown = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);

/// The original `insertText:replacementRange:` and `keyDown:`. `None` where either is missing, and
/// neither is replaced.
static ORIGINALS: OnceLock<Option<(InsertText, KeyDown)>> = OnceLock::new();

thread_local! {
    /// Inserted text of the current key press, not yet attached to its event.
    static INSERTED: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Whether the view is handling a key press.
    static IN_KEY: Cell<bool> = const { Cell::new(false) };
    /// Whether the composition is being discarded.
    static DISCARDING: Cell<bool> = const { Cell::new(false) };
}

/// Swizzles the content view's `insertText:replacementRange:` and `keyDown:` to capture text
/// committed without preedit, which winit does not dispatch (such as Chinese punctuation,
/// full-width letters and picked emoji). Call before the window receives keys.
pub(crate) fn capture_inserted_text(window: &Window) {
    if let Some(view) = ns_view(window) {
        capture(view.class());
    }
}

fn capture(class: &AnyClass) {
    // SAFETY: `class` is valid. A missing method gives null, which is checked. `InsertText` and
    // `KeyDown` match the methods and, like `Imp`, are `extern "C-unwind"` function pointers.
    ORIGINALS.get_or_init(|| unsafe {
        let insert = ffi::class_getInstanceMethod(class, sel!(insertText:replacementRange:));
        let key = ffi::class_getInstanceMethod(class, sel!(keyDown:));
        if insert.is_null() || key.is_null() {
            return None;
        }
        let imp = std::mem::transmute::<InsertText, Imp>(insert_text);
        let insert = ffi::method_setImplementation(insert, imp)?;
        let imp = std::mem::transmute::<KeyDown, Imp>(key_down);
        let key = ffi::method_setImplementation(key, imp)?;
        Some((
            std::mem::transmute::<Imp, InsertText>(insert),
            std::mem::transmute::<Imp, KeyDown>(key),
        ))
    });
}

extern "C-unwind" fn key_down(this: *mut AnyObject, cmd: Sel, event: *mut AnyObject) {
    if let Some(Some((_, original))) = ORIGINALS.get() {
        let outer = IN_KEY.replace(true);
        original(this, cmd, event);
        IN_KEY.set(outer);
    }
}

extern "C-unwind" fn insert_text(
    this: *mut AnyObject,
    cmd: Sel,
    text: *mut AnyObject,
    range: NSRange,
) {
    let Some(Some((original, _))) = ORIGINALS.get() else {
        return;
    };
    // An input method may answer the end of its composition with the text composed so far.
    if DISCARDING.get() {
        return;
    }
    // SAFETY: AppKit calls on the main thread. `this` is a valid content view and `text` an
    // NSString or NSAttributedString. The string is copied at once.
    let (marked, inserted) = unsafe {
        let marked: Bool = msg_send![this, hasMarkedText];
        let inserted = text.as_ref().and_then(|text| {
            let attributed: Bool = msg_send![text, isKindOfClass: class!(NSAttributedString)];
            let string: *mut AnyObject = if attributed.as_bool() {
                msg_send![text, string]
            } else {
                (text as *const AnyObject).cast_mut()
            };
            try_rust_string(string)
        });
        (marked.as_bool(), inserted)
    };
    if IN_KEY.get() {
        if !marked {
            INSERTED.with_borrow_mut(|slot| *slot = inserted);
        }
        return original(this, cmd, text, range);
    }
    // Nothing winit would commit.
    if inserted.is_none_or(|text| text.is_empty() || text.starts_with(char::is_control)) {
        return original(this, cmd, text, range);
    }
    // SAFETY: as above. The methods are those of `NSTextInputClient`, which the view implements.
    unsafe {
        // winit commits only marked text.
        if !marked {
            let start = NSRange {
                location: 0,
                length: 0,
            };
            let _: () = msg_send![
                this,
                setMarkedText: text,
                selectedRange: start,
                replacementRange: range
            ];
        }
        original(this, cmd, text, range);
        // winit ends a commit with the key press it came from, and would take the next one for it.
        discard(this);
    }
}

/// Ends the composition of `view` without taking its text.
///
/// # Safety
///
/// `view` is a live view that implements `NSTextInputClient`, on the main thread.
unsafe fn discard(view: *mut AnyObject) {
    let outer = DISCARDING.replace(true);
    // SAFETY: guaranteed by the caller.
    let _: () = unsafe { msg_send![view, unmarkText] };
    DISCARDING.set(outer);
}

/// Ends the composition in `window`, if there is one, so that the input method does not go on with
/// it. Call before winit forgets the marked text.
pub(crate) fn discard_composition(window: &Window) {
    let Some(view) = ns_view(window) else {
        return;
    };
    // SAFETY: methods of `NSTextInputClient` on a live view that implements it, on the main thread.
    unsafe {
        let marked: Bool = msg_send![view, hasMarkedText];
        if marked.as_bool() {
            discard((view as *const AnyObject).cast_mut());
        }
    }
}

/// Replaces the event's text with the inserted text.
pub(crate) fn with_inserted_text(mut event: KeyEvent) -> KeyEvent {
    if event.state != ElementState::Pressed {
        return event;
    }
    let inserted = INSERTED.with_borrow_mut(Option::take);
    if let Some(inserted) = inserted
        && let Some(text) = &event.text
        && text.as_str() != inserted
        && !inserted.chars().any(char::is_control)
    {
        let text = winit::keyboard::SmolStr::new(inserted);
        event.logical_key = Key::Character(text.clone());
        event.text = Some(text);
    }
    event
}
