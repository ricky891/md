//! Files the OS asks us to open after launch.
//!
//! On macOS, Finder's "Open With" and double-clicking a file don't pass the
//! path on the command line. AppKit sends an "open documents" event to the
//! application delegate instead. We install a small delegate that queues those
//! paths, and the app drains the queue every frame.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use eframe::egui;

static QUEUE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static CTX: OnceLock<egui::Context> = OnceLock::new();

/// Queue a path to be opened and wake the UI.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn push(path: PathBuf) {
    if std::env::var_os("MD_LOG").is_some() {
        eprintln!("md: OS requested open: {}", path.display());
    }
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push(path);
    if let Some(ctx) = CTX.get() {
        ctx.request_repaint();
    }
}

/// Register the egui context so new paths trigger a repaint.
pub fn set_context(ctx: &egui::Context) {
    let _ = CTX.set(ctx.clone());
}

/// Take the most recently queued path, discarding older ones.
pub fn take_latest() -> Option<PathBuf> {
    let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    let last = q.pop();
    q.clear();
    last
}

#[cfg(target_os = "macos")]
pub mod macos {
    use objc2::runtime::{AnyClass, AnyObject, Sel};
    use objc2::{ffi, sel};
    use objc2_app_kit::NSDocumentController;
    use objc2_foundation::{MainThreadMarker, NSArray, NSString, NSURL};

    /// `-[NSApplicationDelegate application:openURLs:]`
    extern "C" fn application_open_urls(
        _this: &AnyObject,
        _cmd: Sel,
        _app: &AnyObject,
        urls: &NSArray<NSURL>,
    ) {
        for url in urls.iter() {
            // SAFETY: plain property reads on a valid NSURL.
            let path = unsafe { url.isFileURL().then(|| url.path()).flatten() };
            if let Some(path) = path {
                super::push(path.to_string().into());
            }
        }
    }

    /// Teach winit's application delegate to accept "open documents" events.
    ///
    /// winit installs its own `NSApplicationDelegate` and aborts if it is
    /// replaced, so instead of setting a new delegate we add the
    /// `application:openURLs:` method to winit's delegate class. Must be
    /// called after the event loop is built and before it runs, so the
    /// launch-time open event is caught.
    pub fn install() {
        let Some(cls) = AnyClass::get("WinitApplicationDelegate") else {
            return;
        };
        let imp: unsafe extern "C" fn(&AnyObject, Sel, &AnyObject, &NSArray<NSURL>) =
            application_open_urls;
        // SAFETY: the class exists, the selector and type encoding
        // ("v@:@@" = void, self, _cmd, id, id) match the function signature,
        // and class_addMethod is a no-op if the method already exists.
        unsafe {
            ffi::class_addMethod(
                cls as *const AnyClass as *mut ffi::objc_class,
                sel!(application:openURLs:).as_ptr(),
                Some(std::mem::transmute::<
                    unsafe extern "C" fn(&AnyObject, Sel, &AnyObject, &NSArray<NSURL>),
                    unsafe extern "C" fn(),
                >(imp)),
                c"v@:@@".as_ptr(),
            );
        }
    }

    /// Add a file to the system recent-documents list, which macOS shows in
    /// the Dock icon's right-click menu (and the app's Open Recent menu).
    pub fn note_recent(path: &std::path::Path) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Ok(abs) = path.canonicalize() else { return };
        let ns_path = NSString::from_str(&abs.to_string_lossy());
        // SAFETY: called on the main thread with valid objects.
        unsafe {
            let url = NSURL::fileURLWithPath(&ns_path);
            NSDocumentController::sharedDocumentController(mtm).noteNewRecentDocumentURL(&url);
        }
    }

    /// Clear the system recent-documents list.
    pub fn clear_recent() {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        // SAFETY: called on the main thread.
        unsafe { NSDocumentController::sharedDocumentController(mtm).clearRecentDocuments(None) };
    }
}

/// Remember `path` in the OS recent-documents list, where supported.
pub fn note_recent(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    macos::note_recent(path);
    #[cfg(not(target_os = "macos"))]
    let _ = path;
}

/// Clear the OS recent-documents list, where supported.
pub fn clear_recent() {
    #[cfg(target_os = "macos")]
    macos::clear_recent();
}
