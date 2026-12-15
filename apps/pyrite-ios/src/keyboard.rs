//! The soft keyboard's height, from UIKit's keyboard notifications: winit 0.30 tells the window
//! nothing of it (the window keeps its size, and the keyboard covers its bottom), so the content
//! would stay under the keyboard. One observer, the only `unsafe` of the iOS app: the notification
//! is read through objc2's message sends (docs/ios.md, the soft keyboard).

#![allow(unsafe_code)]

use std::ffi::CStr;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};

use block2::RcBlock;
use objc2::encode::{Encode, Encoding};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

/// The keyboard's height in points, 0 while it is hidden (the `f32`'s bits).
static HEIGHT: AtomicU32 = AtomicU32::new(0);

/// The keyboard's height in points, 0 while it is hidden.
pub fn height() -> f32 {
    f32::from_bits(HEIGHT.load(Ordering::Relaxed))
}

/// Follow the keyboard from now on. Called once, on the main thread, before the window starts.
pub fn watch() {
    observe(c"UIKeyboardWillShowNotification", |note| set(keyboard_height(note)));
    observe(c"UIKeyboardWillHideNotification", |_| set(0.0));
}

fn set(points: f32) {
    HEIGHT.store(points.to_bits(), Ordering::Relaxed);
}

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

unsafe impl Encode for Rect {
    const ENCODING: Encoding = Encoding::Struct(
        "CGRect",
        &[
            Encoding::Struct("CGPoint", &[Encoding::Double, Encoding::Double]),
            Encoding::Struct("CGSize", &[Encoding::Double, Encoding::Double]),
        ],
    );
}

/// The keyboard's height at the end of the notification's animation (its frame's height).
fn keyboard_height(note: &AnyObject) -> f32 {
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
fn ns_string(text: &CStr) -> *mut AnyObject {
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
    unsafe {
        let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
        let _: *mut AnyObject = msg_send![
            center,
            addObserverForName: ns_string(name),
            object: ptr::null_mut::<AnyObject>(),
            queue: ptr::null_mut::<AnyObject>(),
            usingBlock: &*block
        ];
    }
}
