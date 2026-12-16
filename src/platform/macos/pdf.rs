//! "Export as PDF": print the exported HTML page to a PDF file with `WebKit`.
//!
//! A `WKWebView` in an off-screen window loads the page from a temporary
//! file. Once it has loaded, an `NSPrintOperation` saves it straight to the
//! chosen file (no print or progress panel), paginated for the user's default
//! paper size. Nothing is shown on screen. The result arrives later, as an
//! [`AppEvent::PdfExported`].

use std::cell::RefCell;
use std::ffi::c_void;
use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{ClassType, DeclaredClass, declare_class, msg_send, msg_send_id, mutability, sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSBackingStoreType, NSPrintInfo,
    NSPrintJobSavingURL, NSPrintOperation, NSPrintSaveJob, NSPrintingPaginationMode, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{
    MainThreadMarker, NSError, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
};
use objc2_web_kit::{WKNavigation, WKNavigationDelegate, WKWebView, WKWebViewConfiguration};

use crate::events::{self, AppEvent};

/// Page margins, in points (half an inch).
const MARGIN: f64 = 36.0;

#[derive(Debug)]
pub(crate) struct ExportIvars {
    /// The temporary HTML page, removed when the export ends.
    html: PathBuf,
    /// Where the PDF goes.
    pdf: PathBuf,
    /// The off-screen window holding the web view; `None` once finished.
    window: RefCell<Option<Retained<NSWindow>>>,
    web_view: RefCell<Option<Retained<WKWebView>>>,
}

declare_class!(
    /// Drives one export: loads the page, prints it, reports the result.
    #[derive(Debug)]
    pub(crate) struct PdfExport;

    // SAFETY: NSObject has no subclassing requirements, and the class is
    // only used on the main thread (`MainThreadOnly`).
    unsafe impl ClassType for PdfExport {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "MdPdfExport";
    }

    impl DeclaredClass for PdfExport {
        type Ivars = ExportIvars;
    }

    // SAFETY: NSObjectProtocol has no additional safety requirements.
    unsafe impl NSObjectProtocol for PdfExport {}

    // SAFETY: the methods match the protocol's signatures.
    unsafe impl WKNavigationDelegate for PdfExport {
        #[method(webView:didFinishNavigation:)]
        fn did_finish(&self, web_view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.print(web_view);
        }

        #[method(webView:didFailNavigation:withError:)]
        fn did_fail(
            &self,
            _web_view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            error: &NSError,
        ) {
            self.finish(Err(error_text(error)));
        }

        #[method(webView:didFailProvisionalNavigation:withError:)]
        fn did_fail_provisional(
            &self,
            _web_view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            error: &NSError,
        ) {
            self.finish(Err(error_text(error)));
        }
    }

    // SAFETY: the selector's signature is the one `NSPrintOperation` calls
    // its delegate with: (void, operation, BOOL success, void *context).
    unsafe impl PdfExport {
        #[method(printOperationDidRun:success:contextInfo:)]
        fn print_did_run(&self, _op: &NSPrintOperation, success: bool, _context: *mut c_void) {
            if success {
                self.finish(Ok(()));
            } else {
                self.finish(Err("printing to PDF did not finish".to_owned()));
            }
        }
    }
);

thread_local! {
    /// Exports in progress. `AppKit` doesn't retain delegates, so this keeps
    /// each one alive until it reports back.
    static RUNNING: RefCell<Vec<Retained<PdfExport>>> = const { RefCell::new(Vec::new()) };
}

/// Start printing the HTML page at `html` (a temporary file, removed
/// afterwards) to `pdf`.
pub(crate) fn export(html: &Path, pdf: &Path) {
    let Some(mtm) = MainThreadMarker::new() else {
        finish_with(html, pdf, Err("not on the main thread".to_owned()));
        return;
    };
    let this = mtm.alloc().set_ivars(ExportIvars {
        html: html.to_owned(),
        pdf: pdf.to_owned(),
        window: RefCell::new(None),
        web_view: RefCell::new(None),
    });
    // SAFETY: `init` is NSObject's designated initializer.
    let this: Retained<PdfExport> = unsafe { msg_send_id![super(this), init] };
    RUNNING.with(|r| r.borrow_mut().push(this.clone()));
    this.start(mtm);
}

impl PdfExport {
    fn start(&self, mtm: MainThreadMarker) {
        let ivars = self.ivars();
        // Lay the page out at the printable width of the default paper.
        // SAFETY: plain getters on a fresh copy of the shared print info.
        let width = unsafe { NSPrintInfo::sharedPrintInfo().paperSize().width } - 2.0 * MARGIN;
        let frame = NSRect::new(
            NSPoint::new(-20_000.0, -20_000.0),
            NSSize::new(width, 800.0),
        );
        // SAFETY: on the main thread. The window, web view and delegate are
        // kept in `ivars` until `finish`, so none is freed while in use.
        unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                mtm.alloc(),
                frame,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::NSBackingStoreBuffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            let config = WKWebViewConfiguration::new();
            let web_view = WKWebView::initWithFrame_configuration(
                mtm.alloc(),
                NSRect::new(NSPoint::ZERO, frame.size),
                &config,
            );
            // Print the light styles even when the system is in dark mode.
            web_view.setAppearance(NSAppearance::appearanceNamed(NSAppearanceNameAqua).as_deref());
            web_view.setNavigationDelegate(Some(ProtocolObject::from_ref(self)));
            window.setContentView(Some(&web_view));

            let page = NSURL::fileURLWithPath(&NSString::from_str(&ivars.html.to_string_lossy()));
            // Let the page read local images anywhere on disk, as the HTML
            // export opened in a browser can.
            let root = NSURL::fileURLWithPath(&NSString::from_str("/"));
            web_view.loadFileURL_allowingReadAccessToURL(&page, &root);

            *ivars.window.borrow_mut() = Some(window);
            *ivars.web_view.borrow_mut() = Some(web_view);
        }
    }

    fn print(&self, web_view: &WKWebView) {
        let ivars = self.ivars();
        let Some(window) = ivars.window.borrow().clone() else {
            return;
        };
        // SAFETY: on the main thread; `info` is a private copy, so the
        // app-wide print settings are untouched. `self` is the delegate and
        // stays alive (in `RUNNING`) until the operation calls it back.
        unsafe {
            let shared = NSPrintInfo::sharedPrintInfo();
            let info: Retained<NSPrintInfo> = msg_send_id![&*shared, copy];
            info.setJobDisposition(NSPrintSaveJob);
            let url = NSURL::fileURLWithPath(&NSString::from_str(&ivars.pdf.to_string_lossy()));
            let dict = info.dictionary();
            let _: () = msg_send![&*dict, setObject: &*url, forKey: NSPrintJobSavingURL];
            info.setTopMargin(MARGIN);
            info.setBottomMargin(MARGIN);
            info.setLeftMargin(MARGIN);
            info.setRightMargin(MARGIN);
            info.setHorizontalPagination(NSPrintingPaginationMode::Fit);
            info.setVerticalPagination(NSPrintingPaginationMode::Automatic);
            info.setHorizontallyCentered(false);
            info.setVerticallyCentered(false);

            let op = web_view.printOperationWithPrintInfo(&info);
            op.setShowsPrintPanel(false);
            op.setShowsProgressPanel(false);
            // WebKit draws nothing into a print view with an empty frame.
            if let Some(view) = op.view() {
                view.setFrame(web_view.frame());
            }
            op.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                &window,
                Some(self as &AnyObject),
                Some(sel!(printOperationDidRun:success:contextInfo:)),
                std::ptr::null_mut(),
            );
        }
    }

    /// Report the result once, then release everything.
    fn finish(&self, result: Result<(), String>) {
        let ivars = self.ivars();
        let Some(window) = ivars.window.borrow_mut().take() else {
            return; // already finished
        };
        if let Some(web_view) = ivars.web_view.borrow_mut().take() {
            // SAFETY: on the main thread; clearing a delegate is always valid.
            unsafe { web_view.setNavigationDelegate(None) };
        }
        window.close();
        finish_with(&ivars.html, &ivars.pdf, result);
        RUNNING.with(|r| {
            r.borrow_mut()
                .retain(|e| !std::ptr::eq(&raw const **e, self));
        });
    }
}

fn finish_with(html: &Path, pdf: &Path, result: Result<(), String>) {
    let _ = std::fs::remove_file(html);
    events::post(AppEvent::PdfExported {
        path: pdf.to_owned(),
        result,
    });
}

fn error_text(error: &NSError) -> String {
    error.localizedDescription().to_string()
}
