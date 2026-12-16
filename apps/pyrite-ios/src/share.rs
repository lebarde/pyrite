//! The share sheet (`file.share`) on iOS: a note's text handed to UIKit's `UIActivityViewController`,
//! shown from the window's root view controller (on an iPad, as a popover from the window's view).
//! Messages only, through objc2: the classes are UIKit's, the objects are the window's
//! (docs/ios.md).

#![allow(unsafe_code)]

use std::ffi::CString;
use std::ptr;

use objc2::runtime::AnyObject;
use objc2::{class, msg_send, sel};

use crate::keyboard::{self, View};

/// Take the soft keyboard down before the sheet shows: the window's view resigns, the application
/// sends the resignation to whatever responder holds the keyboard, and the window ends its editing.
/// UIKit drops the keyboard a moment later, so the sheet is shown after it (ios.rs).
pub fn hide_keyboard(view: &View) {
    let view = view.object();
    // SAFETY: the same messages as `present`, to the window's view and application.
    unsafe {
        let window: *mut AnyObject = msg_send![view, window];
        let resigned: bool = msg_send![view, resignFirstResponder];
        let ended: bool = match window.as_ref() {
            Some(window) => msg_send![window, endEditing: true],
            None => false,
        };
        let app: *mut AnyObject = msg_send![class!(UIApplication), sharedApplication];
        let sent: bool = match app.as_ref() {
            Some(app) => {
                msg_send![app, sendAction: sel!(resignFirstResponder), to: ptr::null_mut::<AnyObject>(), from: ptr::null_mut::<AnyObject>(), forEvent: ptr::null_mut::<AnyObject>()]
            }
            None => false,
        };
        let still: bool = msg_send![view, isFirstResponder];
        log::info!(
            "share sheet: keyboard down (resigned: {resigned}, ended: {ended}, sent: {sent}, still first: {still})"
        );
    }
}

/// Show the share sheet with `text` as its item (the apps that take text offer themselves).
pub fn present(view: &View, text: &str) {
    let Ok(text) = CString::new(text) else {
        log::error!("the note's text has a NUL character: nothing shared");
        return;
    };
    let view = view.object();
    // SAFETY: each message is UIKit's, to an object the window owns (the window, its root view
    // controller, the sheet made here). UIKit keeps the presented sheet while it is shown.
    unsafe {
        let window: *mut AnyObject = msg_send![view, window];
        let Some(window) = window.as_ref() else {
            log::error!("the share sheet has no window to show in");
            return;
        };
        let root: *mut AnyObject = msg_send![window, rootViewController];
        let Some(root) = root.as_ref() else {
            log::error!("the share sheet has no view controller to show from");
            return;
        };
        let body = keyboard::ns_string(&text);
        let items: *mut AnyObject = msg_send![class!(NSArray), arrayWithObject: body];
        let made: *mut AnyObject = msg_send![class!(UIActivityViewController), alloc];
        let sheet: *mut AnyObject =
            msg_send![made, initWithActivityItems: items, applicationActivities: ptr::null_mut::<AnyObject>()];
        let Some(sheet) = sheet.as_ref() else {
            log::error!("the share sheet couldn't be made");
            return;
        };
        // An iPad shows the sheet as a popover, which must say what it points from.
        let popover: *mut AnyObject = msg_send![sheet, popoverPresentationController];
        if let Some(popover) = popover.as_ref() {
            let _: () = msg_send![popover, setSourceView: view];
        }
        let _: () =
            msg_send![root, presentViewController: sheet, animated: true, completion: ptr::null_mut::<AnyObject>()];
    }
    log::info!("share sheet presented");
}
