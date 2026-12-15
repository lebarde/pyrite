//! The soft keyboard, from UIKit's side: the soft keyboard's height (UIKit's keyboard notifications:
//! winit 0.30 tells the window nothing of it, and the content would stay under the keyboard), and
//! Return. winit makes UIKit's `insertText:` "\n" a character that egui drops, so this module
//! replaces `insertText:` on winit's view once: the Returns are counted for the window, and the
//! other text goes to winit as before (docs/ios.md, the soft keyboard). The only `unsafe` of the iOS
//! app, with objc2's message sends (`share.rs` sends to the same view).

#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::NonNull;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use block2::RcBlock;
use objc2::encode::{Encode, Encoding};
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{class, msg_send, sel};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::typing::{self, Piece};

/// The keyboard's height in points, 0 while it is hidden (the `f32`'s bits).
static HEIGHT: AtomicU32 = AtomicU32::new(0);
/// The Returns pressed since the window last took them.
static RETURNS: AtomicU32 = AtomicU32::new(0);
/// winit's `insertText:`, which the replacement calls for all the text but the Returns.
static INSERT_TEXT: OnceLock<Imp> = OnceLock::new();

/// The signature of `insertText:`: the object, the selector, the text (an `NSString`).
type InsertText = unsafe extern "C" fn(*mut AnyObject, Sel, *mut AnyObject);

/// The keyboard's height in points, 0 while it is hidden.
pub fn height() -> f32 {
    f32::from_bits(HEIGHT.load(Ordering::Relaxed))
}

/// The Returns pressed since the last call: the window takes each one as an Enter key.
pub fn take_returns() -> u32 {
    RETURNS.swap(0, Ordering::Relaxed)
}

/// Follow the keyboard from now on. Called once, on the main thread, before the window starts.
pub fn watch() {
    observe(c"UIKeyboardWillShowNotification", |note| set(keyboard_height(note)));
    observe(c"UIKeyboardWillHideNotification", |_| set(0.0));
}

fn set(points: f32) {
    HEIGHT.store(points.to_bits(), Ordering::Relaxed);
}

/// Replace winit's `insertText:` on its view's class, once: from now on the Returns are counted,
/// not dropped. False while winit's view class doesn't exist yet (the window isn't made).
pub fn install_return() -> bool {
    if INSERT_TEXT.get().is_some() {
        return true;
    }
    let Some(class) = AnyClass::get("WinitUIView") else { return false };
    let Some(method) = class.instance_method(sel!(insertText:)) else { return false };
    let replacement: InsertText = insert_text;
    // SAFETY: `insert_text` has the signature the runtime calls `insertText:` with, and the
    // implementation it replaces is kept (in INSERT_TEXT) for the text that isn't a Return.
    let original = unsafe { method.set_implementation(std::mem::transmute::<InsertText, Imp>(replacement)) };
    INSERT_TEXT.set(original).is_ok()
}

/// winit's `insertText:` with the Returns counted: the text is split at its line breaks, each run
/// goes to winit's method as it was, and each Return is counted for the window (the next frame
/// takes it as an Enter key). Text without a line break goes through untouched.
extern "C" fn insert_text(this: *mut AnyObject, sel: Sel, text: *mut AnyObject) {
    let Some(&original) = INSERT_TEXT.get() else { return };
    // SAFETY: `original` is the implementation `install_return` replaced, with `InsertText`'s signature.
    let original = unsafe { std::mem::transmute::<Imp, InsertText>(original) };
    // SAFETY: UIKit passes an NSString (or nil, which `as_ref` gives as None).
    let Some(string) = (unsafe { text.as_ref() }) else { return };
    // SAFETY: an NSString's UTF8String is a NUL-terminated C string, valid while the string is.
    let utf8: *const c_char = unsafe { msg_send![string, UTF8String] };
    if utf8.is_null() {
        return;
    }
    // SAFETY: as above: the pointer is valid for this call.
    let said = unsafe { CStr::from_ptr(utf8) }.to_string_lossy();
    let pieces = typing::pieces(&said);
    if !pieces.contains(&Piece::Return) {
        // SAFETY: the call goes on to winit's method exactly as UIKit made it.
        unsafe { original(this, sel, text) };
        return;
    }
    for piece in pieces {
        match piece {
            Piece::Return => {
                RETURNS.fetch_add(1, Ordering::Relaxed);
            }
            Piece::Text(run) => {
                let Ok(run) = CString::new(run) else { continue };
                let run_text = ns_string(&run);
                // SAFETY: as above, with an NSString made for this call.
                unsafe { original(this, sel, run_text) };
            }
        }
    }
}

/// The window's view: winit's `WinitUIView`, the object the keyboard's text goes to. It lives as
/// long as the window, which lives as long as the app runs.
#[derive(Clone, Copy)]
pub struct View(NonNull<AnyObject>);

impl View {
    /// The view of the window eframe made (its raw window handle, UIKit's `ui_view`).
    pub fn of(frame: &eframe::Frame) -> Option<View> {
        let handle = frame.window_handle().ok()?;
        let RawWindowHandle::UiKit(handle) = handle.as_raw() else { return None };
        Some(View(handle.ui_view.cast()))
    }

    /// The view as an object, to message.
    pub fn object(&self) -> &AnyObject {
        // SAFETY: the view lives as long as the window (see the type's note).
        unsafe { self.0.as_ref() }
    }
}

/// Type `text` into the view as the keyboard does: `insertText:` with the NSString, on the main
/// queue (UIKit's own calls come from its run loop, not from inside a frame).
pub fn type_text(view: &View, text: &str) {
    let Ok(text) = CString::new(text) else { return };
    let view = view.0.as_ptr() as usize;
    on_main_queue(move || {
        let string = ns_string(&text);
        // SAFETY: `view` is the window's view (see `View`); the message is `insertText:` with an NSString.
        if let Some(view) = unsafe { (view as *mut AnyObject).as_ref() } {
            let _: () = unsafe { msg_send![view, insertText: string] };
        }
    });
}

/// Press Backspace in the view as the keyboard does (`deleteBackward`), on the main queue.
pub fn delete_backward(view: &View) {
    let view = view.0.as_ptr() as usize;
    on_main_queue(move || {
        // SAFETY: as in `type_text`; the message is `deleteBackward`.
        if let Some(view) = unsafe { (view as *mut AnyObject).as_ref() } {
            let _: () = unsafe { msg_send![view, deleteBackward] };
        }
    });
}

/// libdispatch's main queue (the `dispatch_get_main_queue` of C).
#[repr(C)]
struct DispatchQueue {
    _private: [u8; 0],
}

unsafe extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_async(queue: *const DispatchQueue, block: *const c_void);
}

/// Run `work` on the main queue, after the current call returns.
fn on_main_queue(work: impl Fn() + 'static) {
    let block = RcBlock::new(move || work());
    let block: *const c_void = std::ptr::from_ref(&*block).cast();
    // SAFETY: libdispatch copies the block (so the RcBlock may go) and runs it on the main queue.
    unsafe { dispatch_async(&raw const _dispatch_main_q, block) };
}

/// The keyboard's height at the end of the notification's animation (its frame's height).
fn keyboard_height(note: &AnyObject) -> f32 {
    /// A `CGRect`, the keyboard's frame in its user info.
    #[repr(C)]
    #[derive(Clone, Copy)]
    #[allow(dead_code)] // read through its encoding: only `height` is used
    struct Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    // SAFETY: the encoding describes the `CGRect` layout (two points of doubles and a size).
    unsafe impl Encode for Rect {
        const ENCODING: Encoding = Encoding::Struct(
            "CGRect",
            &[
                Encoding::Struct("CGPoint", &[Encoding::Double, Encoding::Double]),
                Encoding::Struct("CGSize", &[Encoding::Double, Encoding::Double]),
            ],
        );
    }

    // SAFETY: the messages read the notification's user info, as UIKit documents it.
    unsafe {
        let info: *mut AnyObject = msg_send![note, userInfo];
        let Some(info) = info.as_ref() else { return 0.0 };
        let value: *mut AnyObject = msg_send![info, objectForKey: ns_string(c"UIKeyboardFrameEndUserInfoKey")];
        let Some(value) = value.as_ref() else { return 0.0 };
        let frame: Rect = msg_send![value, CGRectValue];
        frame.height as f32
    }
}

/// An `NSString` (autoreleased, as the system keeps the names and keys it is given).
pub fn ns_string(text: &CStr) -> *mut AnyObject {
    // SAFETY: `text` is a NUL-terminated C string, valid for the call.
    unsafe { msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()] }
}

/// Call `change` with each `name` notification of the default center. The center keeps its
/// own copy of the block.
fn observe(name: &CStr, change: fn(&AnyObject)) {
    let block = RcBlock::new(move |note: *mut AnyObject| {
        if let Some(note) = unsafe { note.as_ref() } {
            change(note);
        }
    });
    // SAFETY: the messages register an observer on the default center, as UIKit documents.
    unsafe {
        let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
        let _: *mut AnyObject = msg_send![
            center,
            addObserverForName: ns_string(name),
            object: std::ptr::null_mut::<AnyObject>(),
            queue: std::ptr::null_mut::<AnyObject>(),
            usingBlock: &*block
        ];
    }
}
