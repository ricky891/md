//! macOS integration: event loop setup, "Open With", recent documents.

pub(super) mod menu;

use std::path::Path;

use objc2::runtime::{AnyClass, AnyObject, Sel};
use objc2::{ffi, sel};
use objc2_app_kit::NSDocumentController;
use objc2_foundation::{MainThreadMarker, NSArray, NSString, NSURL};

use crate::events::{self, AppEvent};

/// Build the event loop ourselves so the open-documents handler is in place
/// before `AppKit` delivers the launch-time "open" event.
pub(super) fn run(
    app_name: &str,
    options: eframe::NativeOptions,
    app_creator: eframe::AppCreator<'_>,
) -> eframe::Result {
    let event_loop = winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event()
        .build()
        .map_err(|e| eframe::Error::AppCreation(Box::new(e)))?;
    install_open_urls_handler();
    let mut app = eframe::create_native(app_name, options, app_creator, &event_loop);
    event_loop.run_app(&mut app)?;
    Ok(())
}

/// Implementation of `-[NSApplicationDelegate application:openURLs:]`.
///
/// `AppKit` calls this for Finder "Open With", double-clicks, files dropped on
/// the Dock icon and the Dock's recent-documents menu. Panics cannot unwind
/// out of an `extern "C"` function; they abort instead.
extern "C" fn application_open_urls(
    _this: &AnyObject,
    _cmd: Sel,
    _app: &AnyObject,
    urls: &NSArray<NSURL>,
) {
    for url in urls {
        // SAFETY: plain property reads on an NSURL that AppKit owns for the
        // duration of this call.
        let path = unsafe { url.isFileURL().then(|| url.path()).flatten() };
        if let Some(path) = path {
            events::post(AppEvent::OpenFile(path.to_string().into()));
        }
    }
}

/// Teach winit's application delegate to accept "open documents" events.
///
/// winit installs its own `NSApplicationDelegate` and aborts if it is
/// replaced, so instead of setting a new delegate we add the
/// `application:openURLs:` method to winit's delegate class. Must run after
/// the event loop is built (which registers the class) and before it runs.
fn install_open_urls_handler() {
    type OpenUrls = unsafe extern "C" fn(&AnyObject, Sel, &AnyObject, &NSArray<NSURL>);
    let Some(cls) = AnyClass::get("WinitApplicationDelegate") else {
        log::warn!("winit delegate class not found; \"Open With\" won't work");
        return;
    };
    let imp: OpenUrls = application_open_urls;
    // SAFETY:
    // - `cls` is a registered class, and adding methods to an existing class
    //   is allowed by the Objective-C runtime.
    // - The type encoding "v@:@@" (void; self, _cmd, id, id) matches
    //   `OpenUrls`, so calling through the erased `Imp` type is sound; the
    //   transmute only erases the signature, as `class_addMethod` requires.
    // - `class_addMethod` leaves an existing implementation untouched.
    let added = unsafe {
        ffi::class_addMethod(
            std::ptr::from_ref(cls).cast_mut().cast::<ffi::objc_class>(),
            sel!(application:openURLs:).as_ptr(),
            Some(std::mem::transmute::<OpenUrls, unsafe extern "C" fn()>(imp)),
            c"v@:@@".as_ptr(),
        )
    };
    // `BOOL` is `bool` on arm64 but `i8` on x86_64.
    if objc2::runtime::Bool::from_raw(added).as_bool() {
        log::debug!("installed application:openURLs: handler");
    } else {
        log::warn!("winit delegate already handles application:openURLs:");
    }
}

/// Add a file to the system recent-documents list, which macOS shows in the
/// Dock icon's menu.
pub(super) fn note_recent(path: &Path) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Ok(abs) = path.canonicalize() else { return };
    let ns_path = NSString::from_str(&abs.to_string_lossy());
    // SAFETY: on the main thread (checked above) with valid objects;
    // `noteNewRecentDocumentURL:` accepts any file URL.
    unsafe {
        let url = NSURL::fileURLWithPath(&ns_path);
        NSDocumentController::sharedDocumentController(mtm).noteNewRecentDocumentURL(&url);
    }
}

/// Clear the system recent-documents list.
pub(super) fn clear_recent() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: on the main thread (checked above); a nil sender is allowed.
    unsafe { NSDocumentController::sharedDocumentController(mtm).clearRecentDocuments(None) };
}
