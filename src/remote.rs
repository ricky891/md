//! Images from the web, such as README badges, and images with a size.
//!
//! Two loaders, added after egui's own so they are asked first:
//!
//! - a bytes loader that fetches `http(s)://` URLs on background threads,
//!   with a size cap and a timeout, and can be switched off in Settings;
//! - an image loader that draws
//!   - web images that are SVG. egui's SVG loader only recognises a `.svg`
//!     extension, and badge URLs often have none
//!     (`https://img.shields.io/badge/license-MIT-blue`) or a query after it
//!     (`…/badge.svg?branch=main`). Other web images fall through to egui's
//!     image decoder, which sniffs the bytes itself;
//!   - any image whose URI ends in [`SIZE_FRAGMENT`], which is how an HTML
//!     `<img width height>` reaches the preview (see `html.rs`). The image
//!     is shown at that size in points.
//!
//! An SVG fetched from the web may not reference files of its own: its
//! `xlink:href` paths would otherwise be read from this computer's disk.

use std::collections::HashMap;
use std::io::Read as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use eframe::egui::{
    self, ColorImage,
    load::{self, Bytes, BytesPoll, ImagePoll, LoadError, SizeHint},
};

/// Larger responses are refused (a badge is a few kilobytes).
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);

static ENABLED: AtomicBool = AtomicBool::new(true);

/// Whether web images may be fetched. Turning this off also drops the ones
/// already shown, so they disappear rather than linger.
pub(crate) fn set_enabled(ctx: &egui::Context, on: bool) {
    if ENABLED.swap(on, Ordering::Relaxed) != on {
        if !on {
            lock(&FETCHED).clear();
        }
        ctx.forget_all_images();
    }
}

/// Add the loaders. Call after `egui_extras::install_image_loaders`.
pub(crate) fn install(ctx: &egui::Context) {
    ctx.add_bytes_loader(Arc::new(Fetcher));
    ctx.add_image_loader(Arc::new(Drawer::default()));
}

fn is_web(uri: &str) -> bool {
    uri.starts_with("https://") || uri.starts_with("http://")
}

// ----- fetching ------------------------------------------------------------------

#[derive(Clone)]
enum Fetch {
    Pending,
    Done(Result<(Arc<[u8]>, Option<String>), String>),
}

static FETCHED: LazyLock<Mutex<HashMap<String, Fetch>>> = LazyLock::new(Mutex::default);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Fetcher;

impl load::BytesLoader for Fetcher {
    fn id(&self) -> &'static str {
        "md::remote"
    }

    fn load(&self, ctx: &egui::Context, uri: &str) -> load::BytesLoadResult {
        if !is_web(uri) {
            return Err(LoadError::NotSupported);
        }
        if !ENABLED.load(Ordering::Relaxed) {
            return Err(LoadError::Loading(
                "Web images are turned off in Settings".into(),
            ));
        }
        let mut fetched = lock(&FETCHED);
        match fetched.get(uri) {
            Some(Fetch::Done(Ok((bytes, mime)))) => Ok(BytesPoll::Ready {
                size: None,
                bytes: Bytes::Shared(Arc::clone(bytes)),
                mime: mime.clone(),
            }),
            Some(Fetch::Done(Err(e))) => Err(LoadError::Loading(e.clone())),
            Some(Fetch::Pending) => Ok(BytesPoll::Pending { size: None }),
            None => {
                fetched.insert(uri.to_owned(), Fetch::Pending);
                let (ctx, owned) = (ctx.clone(), uri.to_owned());
                let spawned = std::thread::Builder::new()
                    .name("fetch image".into())
                    .spawn(move || {
                        let result = fetch(&owned);
                        if let Err(e) = &result {
                            log::debug!("couldn't load {owned}: {e}");
                        }
                        lock(&FETCHED).insert(owned, Fetch::Done(result));
                        ctx.request_repaint();
                    });
                if let Err(e) = spawned {
                    let e = format!("couldn't start a download: {e}");
                    fetched.insert(uri.to_owned(), Fetch::Done(Err(e.clone())));
                    return Err(LoadError::Loading(e));
                }
                Ok(BytesPoll::Pending { size: None })
            }
        }
    }

    fn forget(&self, uri: &str) {
        lock(&FETCHED).remove(uri);
    }

    fn forget_all(&self) {
        lock(&FETCHED).clear();
    }

    fn byte_size(&self) -> usize {
        lock(&FETCHED)
            .values()
            .map(|f| match f {
                Fetch::Done(Ok((bytes, _))) => bytes.len(),
                _ => 0,
            })
            .sum()
    }

    fn has_pending(&self) -> bool {
        lock(&FETCHED).values().any(|f| matches!(f, Fetch::Pending))
    }
}

/// Download `uri`, returning its bytes and media type.
fn fetch(uri: &str) -> Result<(Arc<[u8]>, Option<String>), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .user_agent(concat!("md/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let response = agent.get(uri).call().map_err(|e| e.to_string())?;
    let mime = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!("larger than {} MB", MAX_BYTES / 1024 / 1024));
    }
    let mime = if is_svg(mime.as_deref(), &bytes) {
        Some("image/svg+xml".to_owned())
    } else {
        mime
    };
    Ok((bytes.into(), mime))
}

/// Whether a response is SVG, by its media type or, since servers are not
/// always precise about it, by how the content starts.
fn is_svg(mime: Option<&str>, bytes: &[u8]) -> bool {
    if mime.is_some_and(|m| m.trim().to_ascii_lowercase().starts_with("image/svg")) {
        return true;
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]);
    let head = head.trim_start_matches('\u{feff}').trim_start();
    head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg"))
}

// ----- drawing -------------------------------------------------------------------

/// Appended to an image URI to show it at a given size: `#md-size=96x`,
/// `#md-size=x20` or `#md-size=96x20` (points; a missing side keeps the
/// aspect ratio).
pub(crate) const SIZE_FRAGMENT: &str = "#md-size=";

/// A requested width and/or height, in points.
type Size = (Option<f32>, Option<f32>);

/// `uri` without a size fragment, and the size it asks for.
fn split_size(uri: &str) -> (&str, Option<Size>) {
    let Some((base, size)) = uri.rsplit_once(SIZE_FRAGMENT) else {
        return (uri, None);
    };
    let (w, h) = size.split_once('x').unwrap_or((size, ""));
    let parse = |s: &str| s.parse::<f32>().ok().filter(|v| *v > 0.0 && v.is_finite());
    match (parse(w), parse(h)) {
        (None, None) => (base, None),
        size => (base, Some(size)),
    }
}

/// The display size for an image of `natural` size given the requested
/// width and/or height.
fn display_size(natural: egui::Vec2, (w, h): Size) -> egui::Vec2 {
    let aspect = if natural.x > 0.0 {
        natural.y / natural.x
    } else {
        1.0
    };
    match (w, h) {
        (Some(w), Some(h)) => egui::vec2(w, h),
        (Some(w), None) => egui::vec2(w, w * aspect),
        (None, Some(h)) => egui::vec2(if aspect > 0.0 { h / aspect } else { h }, h),
        (None, None) => natural,
    }
}

type Drawn = Result<Arc<ColorImage>, String>;

#[derive(Default)]
struct Drawer {
    cache: Mutex<HashMap<(String, SizeHint), Drawn>>,
}

/// SVG options with the system fonts (badges are mostly text) and without
/// following file references from inside the drawing.
fn svg_options() -> &'static resvg::usvg::Options<'static> {
    static OPTIONS: OnceLock<resvg::usvg::Options<'static>> = OnceLock::new();
    OPTIONS.get_or_init(|| {
        let mut options = resvg::usvg::Options::default();
        options.fontdb_mut().load_system_fonts();
        options.image_href_resolver = resvg::usvg::ImageHrefResolver {
            resolve_data: resvg::usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _| None),
        };
        options
    })
}

impl load::ImageLoader for Drawer {
    fn id(&self) -> &'static str {
        "md::images"
    }

    fn load(&self, ctx: &egui::Context, uri: &str, size_hint: SizeHint) -> load::ImageLoadResult {
        let (base, size) = split_size(uri);
        if size.is_none() && !is_web(base) {
            return Err(LoadError::NotSupported);
        }
        let key = (uri.to_owned(), size_hint);
        if let Some(drawn) = lock(&self.cache).get(&key) {
            return drawn
                .clone()
                .map(|image| ImagePoll::Ready { image })
                .map_err(LoadError::Loading);
        }
        // Only the bytes loaders are asked here: calling back into the image
        // loaders from inside one would deadlock.
        let (bytes, mime) = match ctx.try_load_bytes(base)? {
            BytesPoll::Pending { size } => return Ok(ImagePoll::Pending { size }),
            BytesPoll::Ready { bytes, mime, .. } => (bytes, mime),
        };
        let svg = load::has_extension(base.split('?').next().unwrap_or(base), "svg")
            || is_svg(mime.as_deref(), &bytes);
        if !svg && size.is_none() {
            // A web image that isn't SVG: egui's image decoder takes it.
            return Err(LoadError::NotSupported);
        }
        let image = if svg {
            egui_extras::image::load_svg_bytes_with_size(&bytes, size_hint, svg_options())
        } else {
            egui_extras::image::load_image_bytes(&bytes).map_err(|e| e.to_string())
        };
        let drawn: Drawn = image
            .map(|image| match size {
                Some(size) => {
                    let shown = display_size(image.source_size(), size);
                    image.with_source_size(shown)
                }
                None => image,
            })
            .map(Arc::new);
        lock(&self.cache).insert(key, drawn.clone());
        drawn
            .map(|image| ImagePoll::Ready { image })
            .map_err(LoadError::Loading)
    }

    fn forget(&self, uri: &str) {
        lock(&self.cache).retain(|(u, _), _| u != uri);
    }

    fn forget_all(&self) {
        lock(&self.cache).clear();
    }

    fn byte_size(&self) -> usize {
        lock(&self.cache)
            .values()
            .map(|d| d.as_ref().map_or(0, |image| size_of_val(image.pixels())))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_svg_without_an_extension() {
        assert!(is_svg(Some("image/svg+xml;charset=utf-8"), b""));
        assert!(is_svg(
            None,
            b"  <svg xmlns=\"http://www.w3.org/2000/svg\"/>"
        ));
        assert!(is_svg(
            Some("text/plain"),
            b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"/>"
        ));
        assert!(!is_svg(Some("image/png"), b"\x89PNG\r\n"));
        assert!(!is_svg(None, b"<html><body>Not found</body></html>"));
    }

    #[test]
    fn size_fragments() {
        assert_eq!(
            split_size("a.svg#md-size=96x"),
            ("a.svg", Some((Some(96.0), None)))
        );
        assert_eq!(
            split_size("a.png#md-size=x20"),
            ("a.png", Some((None, Some(20.0))))
        );
        assert_eq!(
            split_size("a.png#md-size=10x20"),
            ("a.png", Some((Some(10.0), Some(20.0))))
        );
        assert_eq!(split_size("a.png#md-size=x"), ("a.png", None));
        assert_eq!(split_size("a.png#top"), ("a.png#top", None));
        let natural = egui::vec2(1024.0, 512.0);
        assert_eq!(
            display_size(natural, (Some(96.0), None)),
            egui::vec2(96.0, 48.0)
        );
        assert_eq!(
            display_size(natural, (None, Some(48.0))),
            egui::vec2(96.0, 48.0)
        );
    }

    #[test]
    fn only_web_urls() {
        assert!(is_web("https://img.shields.io/badge/a-b-blue"));
        assert!(is_web("http://example.com/x.png"));
        assert!(!is_web("file:///tmp/x.svg"));
        assert!(!is_web("mermaid://1.svg"));
    }

    /// A badge's `<image xlink:href="/etc/…">` must not read the file.
    #[test]
    fn web_svgs_cannot_read_local_files() {
        let dir = std::env::temp_dir().join(format!("md-remote-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let secret = dir.join("secret.svg");
        std::fs::write(
            &secret,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><rect width="1" height="1"/></svg>"#,
        )
        .unwrap();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10"><image xlink:href="{}" width="10" height="10"/></svg>"#,
            secret.display()
        );
        let tree = resvg::usvg::Tree::from_str(&svg, svg_options()).unwrap();
        let has_image = tree
            .root()
            .children()
            .iter()
            .any(|n| matches!(n, resvg::usvg::Node::Image(_)));
        std::fs::remove_dir_all(&dir).ok();
        assert!(!has_image, "the referenced file should not have been read");
    }
}
