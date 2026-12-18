//! What NativeActivity can't do from Rust alone, asked of Android's Java side through JNI (the
//! owner's decision of 2026-11-24): the access to all files, for a vault in the device's
//! storage (#35, M35), as Obsidian asks for one; where that storage keeps documents; the
//! share sheet, handing a note to another app (M10); the soft keyboard's text, which Pyrite's
//! one Java class (`packaging/android/java`, the owner's decision of 2026-11-26) hands over; the
//! kind of text the keyboard types (raw in a terminal), and the system's list of keyboards.
//!
//! The `jni` crate does the calls, checked against their signatures; the two `unsafe` here take
//! the activity Android handed over as a Java object ([`with_activity`]), and register the
//! function the Java class calls with what the keyboard wrote ([`start_typing`]).

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use jni::objects::{JClass, JObject, JString, JValue};
use jni::{Env, JavaVM, NativeMethod, jni_sig, jni_str, native_method};
use pyrite_ui::TerminalKeyboard;
use winit::platform::android::activity::AndroidApp;

/// Android 11 (API 30): from it, the access to all files is a setting the user turns on
/// (`MANAGE_EXTERNAL_STORAGE`); before, the storage permission asked at run time.
const ANDROID_11: i32 = 30;

/// Run `f` with Java and the app's activity.
#[allow(unsafe_code)]
fn with_activity<T>(
    app: &AndroidApp,
    f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<T>,
) -> jni::errors::Result<T> {
    // Set by android-activity, with this same `jni`, before `android_main` ran.
    let vm = JavaVM::singleton()?;
    vm.attach_current_thread(|env| {
        let raw = app.activity_as_ptr() as jni::sys::jobject;
        // SAFETY: android-activity keeps this global reference to the activity alive as long as
        // the `AndroidApp` lives (borrowed here), and it is not deleted through the cast, which
        // doesn't own it; `jni` checks it is an object.
        let activity = unsafe { env.as_cast_raw::<JObject>(&raw)? };
        match f(env, &activity) {
            // Java threw: cleared (else every later call fails), and told by its name.
            Err(jni::errors::Error::JavaException) => {
                Err(env.exception_catch().err().unwrap_or(jni::errors::Error::JavaException))
            }
            done => done,
        }
    })
}

/// The system's version (`Build.VERSION.SDK_INT`).
fn sdk(env: &mut Env) -> jni::errors::Result<i32> {
    env.get_static_field(jni_str!("android/os/Build$VERSION"), jni_str!("SDK_INT"), jni_sig!(jint))?.i()
}

/// Whether Android lets the app reach every file of the device's storage.
pub fn all_files_access(app: &AndroidApp) -> bool {
    let answer = with_activity(app, |env, activity| {
        if sdk(env)? >= ANDROID_11 {
            env.call_static_method(
                jni_str!("android/os/Environment"),
                jni_str!("isExternalStorageManager"),
                jni_sig!(() -> jboolean),
                &[],
            )?
            .z()
        } else {
            let permission = env.new_string("android.permission.WRITE_EXTERNAL_STORAGE")?;
            let granted = env
                .call_method(
                    activity,
                    jni_str!("checkSelfPermission"),
                    jni_sig!((permission: JString) -> jint),
                    &[JValue::Object(&permission)],
                )?
                .i()?;
            // PackageManager.PERMISSION_GRANTED.
            Ok(granted == 0)
        }
    });
    answer.unwrap_or_else(|e| {
        log::error!("couldn't tell whether the app reaches all files: {e}");
        false
    })
}

/// Ask Android for the access to all files: from Android 11 its setting for the app, where
/// the user turns it on and comes back; before, the storage permission's question.
pub fn ask_all_files_access(app: &AndroidApp) {
    let asked = with_activity(app, |env, activity| {
        if sdk(env)? >= ANDROID_11 {
            let name = env.call_method(activity, jni_str!("getPackageName"), jni_sig!(() -> JString), &[])?.l()?;
            let name = env.cast_local::<JString>(name)?.try_to_string(env)?;
            let action = env.new_string("android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION")?;
            let package = env.new_string(format!("package:{name}"))?;
            let uri = env
                .call_static_method(
                    jni_str!("android/net/Uri"),
                    jni_str!("parse"),
                    jni_sig!((s: JString) -> android.net.Uri),
                    &[JValue::Object(&package)],
                )?
                .l()?;
            let intent = env.new_object(
                jni_str!("android/content/Intent"),
                jni_sig!((action: JString, uri: android.net.Uri) -> void),
                &[JValue::Object(&action), JValue::Object(&uri)],
            )?;
            env.call_method(
                activity,
                jni_str!("startActivity"),
                jni_sig!((intent: android.content.Intent) -> void),
                &[JValue::Object(&intent)],
            )?;
        } else {
            let permission = env.new_string("android.permission.WRITE_EXTERNAL_STORAGE")?;
            let permissions = env.new_object_array(1, jni_str!("java/lang/String"), &permission)?;
            env.call_method(
                activity,
                jni_str!("requestPermissions"),
                jni_sig!((permissions: JString[], code: jint) -> void),
                &[JValue::Object(&permissions), JValue::Int(1)],
            )?;
        }
        Ok(())
    });
    if let Err(e) = asked {
        log::error!("couldn't ask for the access to all files: {e}");
    }
}

/// The device's shared folder for documents (`Documents`, where Obsidian puts a vault in the
/// device's storage), if Android names one.
pub fn documents_folder(app: &AndroidApp) -> Option<PathBuf> {
    let found = with_activity(app, |env, _| {
        let kind = env
            .get_static_field(jni_str!("android/os/Environment"), jni_str!("DIRECTORY_DOCUMENTS"), jni_sig!(JString))?
            .l()?;
        let dir = env
            .call_static_method(
                jni_str!("android/os/Environment"),
                jni_str!("getExternalStoragePublicDirectory"),
                jni_sig!((kind: JString) -> java.io.File),
                &[JValue::Object(&kind)],
            )?
            .l()?;
        let path = env.call_method(&dir, jni_str!("getAbsolutePath"), jni_sig!(() -> JString), &[])?.l()?;
        env.cast_local::<JString>(path)?.try_to_string(env)
    });
    found.map(PathBuf::from).map_err(|e| log::error!("couldn't find the documents folder: {e}")).ok()
}

/// Hand a note to another app through Android's share sheet (`ACTION_SEND`, as text): `title`
/// as its subject, `text` as its body.
pub fn share(app: &AndroidApp, title: &str, text: &str) {
    let shared = with_activity(app, |env, activity| {
        let action = env.new_string("android.intent.action.SEND")?;
        let intent = env.new_object(
            jni_str!("android/content/Intent"),
            jni_sig!((action: JString) -> void),
            &[JValue::Object(&action)],
        )?;
        let kind = env.new_string("text/plain")?;
        env.call_method(
            &intent,
            jni_str!("setType"),
            jni_sig!((kind: JString) -> android.content.Intent),
            &[JValue::Object(&kind)],
        )?;
        for (key, value) in [("android.intent.extra.SUBJECT", title), ("android.intent.extra.TEXT", text)] {
            let key = env.new_string(key)?;
            let value = env.new_string(value)?;
            env.call_method(
                &intent,
                jni_str!("putExtra"),
                jni_sig!((key: JString, value: JString) -> android.content.Intent),
                &[JValue::Object(&key), JValue::Object(&value)],
            )?;
        }
        let heading = env.new_string(title)?;
        let chooser = env
            .call_static_method(
                jni_str!("android/content/Intent"),
                jni_str!("createChooser"),
                jni_sig!((intent: android.content.Intent, title: java.lang.CharSequence) -> android.content.Intent),
                &[JValue::Object(&intent), JValue::Object(&heading)],
            )?
            .l()?;
        env.call_method(
            activity,
            jni_str!("startActivity"),
            jni_sig!((intent: android.content.Intent) -> void),
            &[JValue::Object(&chooser)],
        )?;
        Ok(())
    });
    if let Err(e) = shared {
        log::error!("couldn't share the note: {e}");
    }
}

/// What the keyboard wrote since the last frame, as the editor's events.
static TYPED: Mutex<Vec<egui::Event>> = Mutex::new(Vec::new());
/// The text before the note's caret, from the last frame (`None`: no note's caret), which the
/// keyboard's copy of the text starts with.
static CARET_BEFORE: Mutex<Option<String>> = Mutex::new(None);

/// `PyriteActivity.caretBefore`, which the Java class calls from the keyboard's thread.
#[allow(deprecated)]
const CARET_METHOD: NativeMethod = native_method! {
    static fn caret_before() -> JString,
};

/// The text before the note's caret, or null when the frame drew no note's caret.
fn caret_before<'local>(env: &mut Env<'local>, _class: JClass<'local>) -> jni::errors::Result<JString<'local>> {
    let before = CARET_BEFORE.lock().ok().and_then(|c| c.clone());
    match before {
        Some(text) => env.new_string(text),
        None => Ok(JString::null()),
    }
}

/// Keep the caret's text for the keyboard, as this frame gave it; the one kept before is
/// returned (`None` also when it can't be read).
pub fn set_caret_before(before: Option<String>) -> Option<String> {
    CARET_BEFORE.lock().ok().and_then(|mut current| std::mem::replace(&mut *current, before))
}
/// The window, woken when the keyboard wrote.
static WINDOW: OnceLock<egui::Context> = OnceLock::new();

/// `PyriteActivity.typed`, which the Java class calls on Android's main thread. (The macro's
/// code calls `fetch_update`, which this toolchain names `try_update`.)
#[allow(deprecated)]
const TYPED_METHOD: NativeMethod = native_method! {
    static fn typed(before: JString, after: JString, text: JString) -> void,
};

/// The keyboard removed `before` just before the caret and `after` just after it, then wrote
/// `text` there: the keys that do it, for the next frame.
fn typed<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    before: JString<'local>,
    after: JString<'local>,
    text: JString<'local>,
) -> jni::errors::Result<()> {
    let (before, after, text) = (before.try_to_string(env)?, after.try_to_string(env)?, text.try_to_string(env)?);
    let events = pyrite_ui::keys::from_keyboard(&before, &after, &text);
    if let Ok(mut typed) = TYPED.lock() {
        typed.extend(events);
    }
    if let Some(ctx) = WINDOW.get() {
        ctx.request_repaint();
    }
    Ok(())
}

/// What the keyboard wrote since the last call.
pub fn take_typed() -> Vec<egui::Event> {
    TYPED.lock().map(|mut t| std::mem::take(&mut *t)).unwrap_or_default()
}

/// Let the Java class hand over what the keyboard writes, waking `ctx`.
#[allow(unsafe_code)]
pub fn start_typing(app: &AndroidApp, ctx: &egui::Context) {
    let _ = WINDOW.set(ctx.clone());
    let registered = with_activity(app, |env, activity| {
        let class = env.get_object_class(activity)?;
        // SAFETY: `native_method!` checked `typed` against the signature it registers, the one
        // `PyriteActivity.typed` declares.
        unsafe { env.register_native_methods(&class, &[TYPED_METHOD, CARET_METHOD]) }
    });
    if let Err(e) = registered {
        log::error!("the keyboard's text won't reach Pyrite: {e}");
    }
}

/// Show or hide the soft keyboard, over the Java class's field.
pub fn keyboard(app: &AndroidApp, show: bool) {
    let done = with_activity(app, |env, activity| {
        env.call_method(activity, jni_str!("keyboard"), jni_sig!((show: jboolean) -> void), &[JValue::Bool(show)])
            .map(|_| ())
    });
    if let Err(e) = done {
        log::error!("couldn't show or hide the keyboard: {e}");
    }
}

/// The caret moved elsewhere (a touch, a key): the keyboard starts afresh, its copy of the text
/// taken again from the words before the caret ([`set_caret_before`]).
pub fn forget_typed(app: &AndroidApp) {
    let done = with_activity(app, |env, activity| {
        env.call_method(activity, jni_str!("forget"), jni_sig!(() -> void), &[]).map(|_| ())
    });
    if let Err(e) = done {
        log::error!("couldn't restart the keyboard: {e}");
    }
}

/// The strings of a Java `String[]`.
fn string_array(env: &mut Env, array: JObject) -> jni::errors::Result<Vec<String>> {
    let names = env.cast_local::<jni::objects::JObjectArray<JString>>(array)?;
    let mut out = Vec::new();
    for i in 0..names.len(env)? {
        let name = names.get_element(env, i)?;
        out.push(name.try_to_string(env)?);
    }
    Ok(out)
}

/// The names of the apps that act on a selected text (Translate…), as Android's text bar lists
/// them.
pub fn text_apps(app: &AndroidApp) -> Vec<String> {
    let found = with_activity(app, |env, activity| {
        let names = env.call_method(activity, jni_str!("textApps"), jni_sig!(() -> java.lang.String[]), &[])?.l()?;
        string_array(env, names)
    });
    found.map_err(|e| log::error!("couldn't list the apps that act on a text: {e}")).unwrap_or_default()
}

/// Tell the keyboard the kind of text the window asks for: raw (no capitals, corrections or
/// suggestions) in a terminal or a password. The keyboard restarts with it.
pub fn raw_text(app: &AndroidApp, raw: bool) {
    let done = with_activity(app, |env, activity| {
        env.call_method(activity, jni_str!("rawText"), jni_sig!((raw: jboolean) -> void), &[JValue::Bool(raw)])
            .map(|_| ())
    });
    if let Err(e) = done {
        log::error!("couldn't tell the keyboard the kind of text: {e}");
    }
}

/// Open Android's list of keyboards, to pick the one that types.
pub fn choose_keyboard(app: &AndroidApp) {
    let done = with_activity(app, |env, activity| {
        env.call_method(activity, jni_str!("chooseKeyboard"), jni_sig!(() -> void), &[]).map(|_| ())
    });
    if let Err(e) = done {
        log::error!("couldn't open the list of keyboards: {e}");
    }
}

/// Which keyboard made for terminals the system has (none, one turned on, or one that types),
/// from the keyboards turned on and the one that types.
pub fn terminal_keyboard(app: &AndroidApp) -> TerminalKeyboard {
    let found = with_activity(app, |env, activity| {
        let enabled = env.call_method(activity, jni_str!("keyboards"), jni_sig!(() -> java.lang.String[]), &[])?.l()?;
        let enabled = string_array(env, enabled)?;
        let in_use = env.call_method(activity, jni_str!("keyboardInUse"), jni_sig!(() -> JString), &[])?.l()?;
        let in_use = env.cast_local::<JString>(in_use)?.try_to_string(env)?;
        Ok((enabled, in_use))
    });
    match found {
        Ok((enabled, in_use)) => TerminalKeyboard::of_system(&enabled, &in_use),
        Err(e) => {
            log::error!("couldn't tell the keyboards: {e}");
            TerminalKeyboard::Absent
        }
    }
}

/// Hand `text` to the app `index` of [`text_apps`]; unless `read_only`, what it gives back is
/// typed over the selection.
pub fn process_text(app: &AndroidApp, index: usize, text: &str, read_only: bool) {
    let done = with_activity(app, |env, activity| {
        let text = env.new_string(text)?;
        let index = i32::try_from(index).unwrap_or(i32::MAX);
        env.call_method(
            activity,
            jni_str!("processText"),
            jni_sig!((app: jint, text: JString, read_only: jboolean) -> void),
            &[JValue::Int(index), JValue::Object(&text), JValue::Bool(read_only)],
        )
        .map(|_| ())
    });
    if let Err(e) = done {
        log::error!("couldn't hand the text to the app: {e}");
    }
}
