//! Android features through JNI: insets, system bar icons, dark mode, clipboard and input method
//! support through the input view of `CpuiActivity`; and frame callbacks through the NDK.

#![allow(unsafe_code)] // VM and activity from raw pointers

mod frame_clock;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use jni::objects::{JByteArray, JClass, JObject, JObjectArray, JString};
use jni::refs::{IntoAuto, Reference};
use jni::strings::JNIStr;
use jni::sys::jint;
use jni::{Env, JValue, JavaVM, NativeMethod, jni_sig, jni_str, native_method};

use winit::event::KeyEvent;
use winit::keyboard::{Key as WinitKey, KeyLocation, ModifiersState, NamedKey};
use winit::platform::android::activity::AndroidApp;

use super::TextEvent;
use crate::input::Key;

pub(crate) use frame_clock::FrameClock;

/// Light status and navigation bar flags of `WindowInsetsController` (dark icons).
const LIGHT_BARS: i32 = 0x8 | 0x10;

static APP: Mutex<Option<AndroidApp>> = Mutex::new(None);

fn app() -> Option<AndroidApp> {
    APP.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The activity is `CpuiActivity`: its input view hosts the input method, and it runs calls that
/// need the UI thread.
static CPUI_ACTIVITY: AtomicBool = AtomicBool::new(false);

/// A focus change reaches the Java UI thread asynchronously. Only accept callbacks for the
/// current editor, even while the previous connection is still alive.
struct TextInput {
    editor: jint,
    events: Vec<TextEvent>,
}

static TEXT_INPUT: Mutex<TextInput> = Mutex::new(TextInput {
    editor: 0,
    events: Vec::new(),
});

fn text_input() -> std::sync::MutexGuard<'static, TextInput> {
    TEXT_INPUT.lock().unwrap_or_else(|e| e.into_inner())
}

/// The latest insets that `CpuiActivity` pushed, in physical pixels: left, top, right, bottom.
static INSETS: Mutex<Option<[i32; 4]>> = Mutex::new(None);

/// `INSETS` changed since the last `take_insets_changed`.
static INSETS_DIRTY: AtomicBool = AtomicBool::new(false);

/// Wakes the event loop and draws the windows, for what the UI thread hands over. The loop ignores
/// the plain wake that `AndroidApp` offers while nothing else is pending.
static WAKE: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);

/// Implements `CpuiInputConnection.textEvent(int, int, String)`.
#[allow(deprecated)] // the macro calls the deprecated `fetch_update`
const TEXT_EVENT: NativeMethod = native_method! {
    static fn text_event(editor: jint, kind: jint, text: JString) -> (),
};

/// Implements `CpuiActivity.backEvent()`.
#[allow(deprecated)] // the macro calls the deprecated `fetch_update`
const BACK_EVENT: NativeMethod = native_method! {
    static fn back_event() -> (),
};

/// Implements `CpuiActivity.insetsChanged(int, int, int, int)`.
#[allow(deprecated)] // the macro calls the deprecated `fetch_update`
const INSETS_CHANGED: NativeMethod = native_method! {
    static fn insets_changed(left: jint, top: jint, right: jint, bottom: jint) -> (),
};

/// Returns whether the activity is `CpuiActivity`.
pub(crate) fn cpui_activity() -> bool {
    CPUI_ACTIVITY.load(Ordering::Relaxed)
}

/// Stores the activity and registers the native methods of `CpuiActivity`.
pub(crate) fn set_app(app: AndroidApp) {
    *APP.lock().unwrap_or_else(|e| e.into_inner()) = Some(app);
    CPUI_ACTIVITY.store(register_natives(), Ordering::Relaxed);
}

/// Release the activity's JNI reference and the event loop proxy when `android_main` returns.
pub(crate) fn clear_app() {
    CPUI_ACTIVITY.store(false, Ordering::Relaxed);
    text_input().events.clear();
    WAKE.lock().unwrap_or_else(|e| e.into_inner()).take();
    APP.lock().unwrap_or_else(|e| e.into_inner()).take();
}

/// `NativeActivity.onDestroy` waits for `android_main` to return. winit processes the destroy
/// command but doesn't forward it, so check the activity when the loop has no surface.
pub(crate) fn destroyed() -> bool {
    with_activity(|env, activity| {
        env.call_method(activity, jni_str!("isDestroyed"), jni_sig!("()Z"), &[])?.z()
    })
    .unwrap_or(false)
}

/// Registers the native methods of the Java classes and returns whether the activity is
/// `CpuiActivity`, not the plain `NativeActivity` even if its classes are in the app.
fn register_natives() -> bool {
    with_activity(|env, activity| {
        let loader = class_loader(env, activity)?;
        let activity_class = load_class(env, &loader, "dev.cpui.CpuiActivity")?;
        if !env.is_instance_of(activity, &activity_class)? {
            return Ok(false);
        }
        let class = load_class(env, &loader, "dev.cpui.CpuiInputConnection")?;
        // SAFETY: `native_method!` matches the signature; Java declares it static.
        unsafe { env.register_native_methods(&class, &[TEXT_EVENT]) }?;
        // SAFETY: `native_method!` matches `CpuiActivity.backEvent()` and `insetsChanged`, which are static.
        unsafe { env.register_native_methods(&activity_class, &[BACK_EVENT, INSETS_CHANGED]) }?;
        // Pushes the insets from now on, starting with the current ones.
        env.call_method(activity, jni_str!("watchInsets"), jni_sig!("()V"), &[])?;
        Ok(true)
    })
    .unwrap_or(false)
}

/// Calls an optional integration shipped as Java source alongside its Rust crate.
/// The application class loader also works on native threads attached by JNI.
#[doc(hidden)]
pub fn with_android_class<T>(
    name: &str,
    f: impl FnOnce(&mut Env<'_>, &JObject<'_>, &JClass<'_>) -> jni::errors::Result<T>,
) -> Option<T> {
    if !cpui_activity() {
        return None;
    }
    with_activity(|env, activity| {
        let loader = class_loader(env, activity)?;
        let class = load_class(env, &loader, name)?;
        f(env, activity, &class)
    })
}

fn class_loader<'local>(
    env: &mut Env<'local>,
    activity: &JObject<'_>,
) -> jni::errors::Result<JObject<'local>> {
    env.call_method(
        activity,
        jni_str!("getClassLoader"),
        jni_sig!("()Ljava/lang/ClassLoader;"),
        &[],
    )?
    .l()
}

/// Finds a class of the app through the activity's class loader.
fn load_class<'local>(
    env: &mut Env<'local>,
    loader: &JObject<'_>,
    name: &str,
) -> jni::errors::Result<JClass<'local>> {
    let name = JObject::from(env.new_string(name)?);
    let class = env.call_method(
        loader,
        jni_str!("loadClass"),
        jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
        &[JValue::Object(&name)],
    )?;
    env.cast_local::<JClass>(class.l()?)
}

/// Sets how the UI thread wakes the event loop; the latest event loop's.
pub(crate) fn set_wake(wake: impl Fn() + Send + 'static) {
    *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(wake));
}

fn wake() {
    if let Some(wake) = &*WAKE.lock().unwrap_or_else(|e| e.into_inner()) {
        wake();
    }
}

/// Queues text input from the input method.
fn text_event<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    editor: jint,
    kind: jint,
    text: JString<'local>,
) -> jni::errors::Result<()> {
    let text = if text.is_null() {
        String::new()
    } else {
        text.try_to_string(env)?
    };
    let event = match kind {
        0 => TextEvent::Commit(text),
        1 => TextEvent::Preedit(text, None),
        2 => TextEvent::Key(Key::Backspace),
        3 => TextEvent::Key(Key::Enter),
        4 => match Key::named(&text) {
            Some(key) => TextEvent::Key(key),
            None => return Ok(()),
        },
        5 => TextEvent::Paste,
        _ => return Ok(()),
    };
    let mut input = text_input();
    if input.editor == editor {
        input.events.push(event);
        drop(input);
        wake();
    }
    Ok(())
}

/// Queues Escape for a system back press.
fn back_event<'local>(_env: &mut Env<'local>, _class: JClass<'local>) -> jni::errors::Result<()> {
    text_input().events.push(TextEvent::Key(Key::Escape));
    wake();
    Ok(())
}

/// Keeps the insets `CpuiActivity` pushed and wakes the event loop if they changed.
fn insets_changed<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    left: jint,
    top: jint,
    right: jint,
    bottom: jint,
) -> jni::errors::Result<()> {
    let sides = Some([left, top, right, bottom]);
    let mut insets = INSETS.lock().unwrap_or_else(|e| e.into_inner());
    if *insets != sides {
        *insets = sides;
        INSETS_DIRTY.store(true, Ordering::Release);
        drop(insets);
        wake();
    }
    Ok(())
}

/// Returns whether the insets changed since the last call.
pub(crate) fn take_insets_changed() -> bool {
    INSETS_DIRTY.swap(false, Ordering::AcqRel)
}

pub(crate) fn text_pending() -> bool {
    !text_input().events.is_empty()
}

pub(crate) fn take_text_events() -> Vec<TextEvent> {
    std::mem::take(&mut text_input().events)
}

/// Restart only when the editor changes. A tap on the same input reopens a dismissed keyboard.
pub(crate) fn sync_text_input(role: Option<accesskit::Role>, restart: bool, tapped: bool) -> bool {
    if !cpui_activity() {
        if tapped
            && role.is_some()
            && let Some(app) = app()
        {
            app.show_soft_input(false);
        }
        return false;
    }
    if restart {
        let editor = {
            let mut input = text_input();
            input.editor = input.editor.wrapping_add(1).max(1);
            // Back is a window command, independent of which input has focus.
            input.events.retain(|e| matches!(e, TextEvent::Key(Key::Escape)));
            input.editor
        };
        let password = role == Some(accesskit::Role::PasswordInput);
        let multiline = role == Some(accesskit::Role::MultilineTextInput);
        with_activity(|env, activity| {
            env.call_method(
                activity,
                jni_str!("setTextInput"),
                jni_sig!("(IZZ)V"),
                &[
                    JValue::Int(if role.is_some() { editor } else { 0 }),
                    JValue::Bool(password),
                    JValue::Bool(multiline),
                ],
            )?;
            Ok(())
        });
    } else if tapped && role.is_some() {
        with_activity(|env, activity| {
            env.call_method(activity, jni_str!("showKeyboard"), jni_sig!("()V"), &[])?;
            Ok(())
        });
    }
    true
}

/// Calls a `CpuiActivity` method that takes a boolean.
fn call_activity_flag(method: &JNIStr, on: bool) {
    with_activity(|env, activity| {
        env.call_method(activity, method, jni_sig!("(Z)V"), &[JValue::Bool(on)])?;
        Ok(())
    });
}

/// winit on Android sends modifier key events without a `ModifiersChanged` event.
/// Keep the two sides separate so releasing one Control does not end the other.
pub(crate) fn modifiers(
    sides: &mut [ModifiersState; 2],
    event: &KeyEvent,
) -> Option<ModifiersState> {
    let flag = match event.logical_key {
        WinitKey::Named(NamedKey::Control) => ModifiersState::CONTROL,
        WinitKey::Named(NamedKey::Shift) => ModifiersState::SHIFT,
        WinitKey::Named(NamedKey::Alt) => ModifiersState::ALT,
        WinitKey::Named(NamedKey::Super) => ModifiersState::SUPER,
        _ => return None,
    };
    let side = usize::from(event.location == KeyLocation::Right);
    sides[side].set(flag, event.state.is_pressed());
    Some(sides[0] | sides[1])
}

/// Night mode bits of `Configuration.uiMode`.
const UI_MODE_NIGHT_MASK: i32 = 0x30;

const UI_MODE_NIGHT_YES: i32 = 0x20;

pub(crate) fn night_mode() -> bool {
    with_configuration(|env, config| {
        let mode = env.get_field(config, jni_str!("uiMode"), jni_sig!(jint))?.i()?;
        Ok(mode & UI_MODE_NIGHT_MASK == UI_MODE_NIGHT_YES)
    })
    .unwrap_or(false)
}

/// The font size as a scale: `Configuration.fontScale`, 1 when unknown.
pub(crate) fn font_scale() -> f32 {
    with_configuration(|env, config| {
        env.get_field(config, jni_str!("fontScale"), jni_sig!(jfloat))?.f()
    })
    .unwrap_or(1.0)
}

pub(crate) fn clipboard_image() -> Option<Vec<u8>> {
    with_android_class("dev.cpui.CpuiClipboard", |env, activity, class| {
        let image = env
            .call_static_method(
                class,
                jni_str!("read"),
                jni_sig!("(Landroid/content/Context;)[[B"),
                &[JValue::Object(activity)],
            )?
            .l()?;
        if image.is_null() {
            return Ok(None);
        }
        let blocks = JObjectArray::<JByteArray>::cast_local(env, image)?;
        let count = blocks.len(env)?;
        if count == 0 {
            return Ok(None);
        }
        let first = blocks.get_element(env, 0)?;
        let mut png = env.convert_byte_array(first)?;
        // A PNG is one block. For transcoded images all but the last block are full.
        png.reserve_exact((count - 1) * png.len());
        for i in 1..count {
            let block = blocks.get_element(env, i)?.auto();
            png.extend_from_slice(&env.convert_byte_array(&*block)?);
        }
        Ok(Some(png))
    })
    .flatten()
}

pub(crate) fn set_clipboard_image(png: &[u8]) {
    with_android_class("dev.cpui.CpuiClipboard", |env, activity, class| {
        let bytes = env.byte_array_from_slice(png)?;
        env.call_static_method(
            class,
            jni_str!("copy"),
            jni_sig!("(Landroid/content/Context;[B)V"),
            &[JValue::Object(activity), JValue::Object(&bytes)],
        )?;
        Ok(())
    });
}

pub(crate) fn clipboard_text() -> Option<String> {
    with_activity(|env, activity| {
        let Some(manager) = clipboard(env, activity)? else {
            return Ok(None);
        };
        let clip = env
            .call_method(
                &manager,
                jni_str!("getPrimaryClip"),
                jni_sig!("()Landroid/content/ClipData;"),
                &[],
            )?
            .l()?;
        if clip.is_null()
            || env.call_method(&clip, jni_str!("getItemCount"), jni_sig!("()I"), &[])?.i()? == 0
        {
            return Ok(None);
        }
        let item = env.call_method(
            &clip,
            jni_str!("getItemAt"),
            jni_sig!("(I)Landroid/content/ClipData$Item;"),
            &[JValue::Int(0)],
        )?;
        // coerceToText would insert an image's content URI into the user's text.
        let item = item.l()?;
        let description = env
            .call_method(
                &clip,
                jni_str!("getDescription"),
                jni_sig!("()Landroid/content/ClipDescription;"),
                &[],
            )?
            .l()?;
        let image_type = env.new_string("image/*")?;
        let image = env
            .call_method(
                &description,
                jni_str!("hasMimeType"),
                jni_sig!("(Ljava/lang/String;)Z"),
                &[JValue::Object(&image_type)],
            )?
            .z()?;
        let text = if image {
            env.call_method(
                &item,
                jni_str!("getText"),
                jni_sig!("()Ljava/lang/CharSequence;"),
                &[],
            )?
            .l()?
        } else {
            env.call_method(
                &item,
                jni_str!("coerceToText"),
                jni_sig!("(Landroid/content/Context;)Ljava/lang/CharSequence;"),
                &[JValue::Object(activity)],
            )?
            .l()?
        };
        if text.is_null() {
            return Ok(None);
        }
        let text = env.call_method(
            &text,
            jni_str!("toString"),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )?;
        let text = env.cast_local::<JString>(text.l()?)?;
        Ok(Some(text.try_to_string(env)?))
    })
    .flatten()
}

pub(crate) fn set_clipboard_text(text: &str) -> bool {
    with_activity(|env, activity| {
        let Some(manager) = clipboard(env, activity)? else {
            return Ok(false);
        };
        let label = JObject::from(env.new_string("")?);
        let text = JObject::from(env.new_string(text)?);
        let clip = env.call_static_method(
            jni_str!("android/content/ClipData"),
            jni_str!("newPlainText"),
            jni_sig!(
                "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;"
            ),
            &[JValue::Object(&label), JValue::Object(&text)],
        )?;
        env.call_method(
            &manager,
            jni_str!("setPrimaryClip"),
            jni_sig!("(Landroid/content/ClipData;)V"),
            &[JValue::Object(&clip.l()?)],
        )?;
        Ok(true)
    })
    .unwrap_or(false)
}

fn clipboard<'local>(
    env: &mut Env<'local>,
    activity: &JObject<'_>,
) -> jni::errors::Result<Option<JObject<'local>>> {
    let name = JObject::from(env.new_string("clipboard")?);
    let manager = env
        .call_method(
            activity,
            jni_str!("getSystemService"),
            jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
            &[JValue::Object(&name)],
        )?
        .l()?;
    Ok((!manager.is_null()).then_some(manager))
}

/// Calls `f` with the activity; `jni` clears Java exceptions and `None` is returned.
fn with_activity<T>(
    f: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> jni::errors::Result<T>,
) -> Option<T> {
    let app = app()?;
    // SAFETY: the VM pointer is valid for the life of the process.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let result = vm.attach_current_thread(|env| {
        env.with_local_frame(8, |env| {
            // SAFETY: a global reference held by android-activity; `JObject` keeps it.
            let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
            f(env, &activity)
        })
    });
    result.ok()
}

/// Calls `f` with the activity's current `Configuration`.
fn with_configuration<T>(
    f: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> jni::errors::Result<T>,
) -> Option<T> {
    with_activity(|env, activity| {
        let resources = env.call_method(
            activity,
            jni_str!("getResources"),
            jni_sig!("()Landroid/content/res/Resources;"),
            &[],
        )?;
        let config = env.call_method(
            &resources.l()?,
            jni_str!("getConfiguration"),
            jni_sig!("()Landroid/content/res/Configuration;"),
            &[],
        )?;
        f(env, &config.l()?)
    })
}

fn with_window<T>(
    f: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> jni::errors::Result<T>,
) -> Option<T> {
    with_activity(|env, activity| {
        let window = env.call_method(
            activity,
            jni_str!("getWindow"),
            jni_sig!("()Landroid/view/Window;"),
            &[],
        )?;
        f(env, &window.l()?)
    })
}

/// Insets covered by system bars, cutouts and keyboard, in physical pixels: left, top, right,
/// bottom. `None` before Android 11 (API 30), which does not force drawing under the bars.
pub(crate) fn insets() -> Option<[i32; 4]> {
    if cpui_activity() {
        return *INSETS.lock().unwrap_or_else(|e| e.into_inner());
    }
    with_window(|env, window| {
        let view = env.call_method(
            window,
            jni_str!("getDecorView"),
            jni_sig!("()Landroid/view/View;"),
            &[],
        )?;
        let insets = env
            .call_method(
                &view.l()?,
                jni_str!("getRootWindowInsets"),
                jni_sig!("()Landroid/view/WindowInsets;"),
                &[],
            )?
            .l()?;
        if insets.is_null() {
            return Ok(None);
        }
        let class = jni_str!("android/view/WindowInsets$Type");
        let mut types = 0;
        for name in [
            jni_str!("systemBars"),
            jni_str!("displayCutout"),
            jni_str!("ime"),
        ] {
            types |= env.call_static_method(class, name, jni_sig!("()I"), &[])?.i()?;
        }
        let edges = env
            .call_method(
                &insets,
                jni_str!("getInsets"),
                jni_sig!("(I)Landroid/graphics/Insets;"),
                &[JValue::Int(types)],
            )?
            .l()?;
        let mut sides = [0; 4];
        for (side, name) in sides.iter_mut().zip([
            jni_str!("left"),
            jni_str!("top"),
            jni_str!("right"),
            jni_str!("bottom"),
        ]) {
            *side = env.get_field(&edges, name, jni_sig!(jint))?.i()?;
        }
        Ok(Some(sides))
    })
    .flatten()
}

/// Light themes get dark system bar icons. Requires Android 11 (API 30).
pub(crate) fn set_bar_appearance(dark: bool) {
    // `CpuiActivity` runs the call on the UI thread, where Android requires it.
    if cpui_activity() {
        call_activity_flag(jni_str!("setBarAppearance"), dark);
        return;
    }
    with_window(|env, window| {
        let controller = env
            .call_method(
                window,
                jni_str!("getInsetsController"),
                jni_sig!("()Landroid/view/WindowInsetsController;"),
                &[],
            )?
            .l()?;
        if controller.is_null() {
            return Ok(());
        }
        let appearance = if dark { 0 } else { LIGHT_BARS };
        env.call_method(
            &controller,
            jni_str!("setSystemBarsAppearance"),
            jni_sig!("(II)V"),
            &[JValue::Int(appearance), JValue::Int(LIGHT_BARS)],
        )?;
        Ok(())
    });
}

/// Routes Back to Escape while a popup or dialog can close.
pub(crate) fn set_back_handled(handled: bool) {
    if cpui_activity() {
        call_activity_flag(jni_str!("setBackHandled"), handled);
    }
}
