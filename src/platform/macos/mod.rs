//! macOS integration: event loop setup, "Open With", recent documents, and
//! making md the default app for Markdown files.

pub(super) mod menu;
pub(super) mod pdf;

use std::path::Path;
use std::sync::Mutex;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Sel};
use objc2::{ffi, msg_send, msg_send_id, sel};
use objc2_app_kit::{NSDocumentController, NSWorkspace};
use objc2_foundation::{MainThreadMarker, NSArray, NSBundle, NSError, NSString, NSURL};

use super::DefaultApp;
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

// ----- default app for Markdown files ------------------------------------------

// `UTType` lives in this framework, which nothing else links.
#[link(name = "UniformTypeIdentifiers", kind = "framework")]
unsafe extern "C" {}

/// md's bundle identifier, from `packaging/macos/Info.plist`.
const BUNDLE_ID: &str = "io.github.ricky891.md";
/// The content type md declares for Markdown files.
const MARKDOWN_TYPE: &str = "net.daringfireball.markdown";

/// The last known answer; `None` means "ask the system".
static DEFAULT_APP: Mutex<Option<DefaultApp>> = Mutex::new(None);

fn default_app_state() -> std::sync::MutexGuard<'static, Option<DefaultApp>> {
    DEFAULT_APP
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) fn markdown_default() -> DefaultApp {
    default_app_state()
        .get_or_insert_with(query_default)
        .clone()
}

pub(super) fn recheck_markdown_default() {
    let mut state = default_app_state();
    // Keep a pending request's state until the system answers it.
    if *state != Some(DefaultApp::Pending) {
        *state = None;
    }
}

/// md's own app bundle, or `None` when running outside it (e.g. `cargo
/// run`), where making the bare binary the default would be wrong.
fn own_bundle() -> Option<Retained<NSURL>> {
    // SAFETY: plain property reads on the main bundle.
    unsafe {
        let bundle = NSBundle::mainBundle();
        let id = bundle.bundleIdentifier()?;
        (id.to_string() == BUNDLE_ID).then(|| bundle.bundleURL())
    }
}

/// The workspace and the Markdown `UTType`, on macOS 12 or later (where the
/// default-app API exists).
fn workspace_and_type() -> Option<(Retained<NSWorkspace>, Retained<AnyObject>)> {
    // SAFETY: `sharedWorkspace` is thread-safe and never nil.
    let ws = unsafe { NSWorkspace::sharedWorkspace() };
    // SAFETY: `respondsToSelector:` takes any selector.
    let available: bool =
        unsafe { msg_send![&ws, respondsToSelector: sel!(URLForApplicationToOpenContentType:)] };
    if !available {
        return None;
    }
    let cls = AnyClass::get("UTType")?;
    let id = NSString::from_str(MARKDOWN_TYPE);
    // SAFETY: `+[UTType typeWithIdentifier:]` takes an NSString and returns
    // a nullable, autoreleased UTType.
    let ty: Option<Retained<AnyObject>> = unsafe { msg_send_id![cls, typeWithIdentifier: &*id] };
    Some((ws, ty?))
}

fn query_default() -> DefaultApp {
    let (Some(app), Some((ws, ty))) = (own_bundle(), workspace_and_type()) else {
        return DefaultApp::Unavailable;
    };
    // SAFETY: `URLForApplicationToOpenContentType:` (macOS 12+, checked in
    // `workspace_and_type`) takes a UTType and returns a nullable NSURL.
    let current: Option<Retained<NSURL>> =
        unsafe { msg_send_id![&ws, URLForApplicationToOpenContentType: &*ty] };
    let path = |url: &NSURL| {
        // SAFETY: plain property read on a valid NSURL.
        unsafe { url.path() }.map(|p| {
            let p = std::path::PathBuf::from(p.to_string());
            p.canonicalize().unwrap_or(p)
        })
    };
    let is_md = current.is_some_and(|url| path(&url).is_some() && path(&url) == path(&app));
    if is_md {
        DefaultApp::Yes
    } else {
        DefaultApp::No
    }
}

pub(super) fn make_markdown_default() {
    let (Some(app), Some((ws, ty))) = (own_bundle(), workspace_and_type()) else {
        return;
    };
    *default_app_state() = Some(DefaultApp::Pending);
    // Called once, on an arbitrary thread, when the system has answered
    // (possibly after asking the user to confirm).
    let done = RcBlock::new(|error: *mut NSError| {
        // SAFETY: the system passes either nil or a valid NSError.
        let result = match unsafe { error.as_ref() } {
            None => {
                log::debug!("md is now the default Markdown app");
                DefaultApp::Yes
            }
            Some(error) => {
                let message = error.localizedDescription().to_string();
                log::warn!("couldn't make md the default Markdown app: {message}");
                DefaultApp::Failed(message)
            }
        };
        *default_app_state() = Some(result);
        events::wake();
    });
    // SAFETY: `setDefaultApplicationAtURL:toOpenContentType:completionHandler:`
    // (macOS 12+, checked in `workspace_and_type`) takes an app bundle URL,
    // a UTType and a `void (^)(NSError *)` block, which `done` is; the
    // system retains the block until it calls it.
    unsafe {
        let _: () = msg_send![
            &ws,
            setDefaultApplicationAtURL: &*app,
            toOpenContentType: &*ty,
            completionHandler: &*done
        ];
    }
}
