//! Mermaid diagrams, rendered natively with `mermaid-rs-renderer` (no
//! browser or JavaScript).
//!
//! In the preview, each fenced ```` ```mermaid ```` block becomes an image
//! whose URI uses the `mermaid://` scheme. A custom egui bytes loader turns
//! those URIs into SVG, rendered on a background thread so the UI never
//! waits; egui's SVG loader then rasterises them at the screen's pixel
//! density. Diagrams with syntax errors are shown as code with the error.
//!
//! HTML export inlines the SVG instead.
//!
//! The approach follows [mdr](https://github.com/CleverCloud/mdr): preprocess a few constructs the
//! renderer doesn't support, and contain renderer panics.

use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};

use eframe::egui::{self, load};
use mermaid_rs_renderer::{RenderOptions, Theme as MermaidTheme};
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
use regex::Regex;

const SCHEME: &str = "mermaid://";
/// Rendered diagrams kept in memory; older ones are re-rendered on demand.
const MAX_CACHED: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Theme {
    Light,
    Dark,
}

impl Theme {
    fn options(self) -> RenderOptions {
        RenderOptions {
            theme: match self {
                Theme::Light => MermaidTheme::modern(),
                Theme::Dark => MermaidTheme::dark(),
            },
            ..RenderOptions::default()
        }
    }
}

// ----- rendering --------------------------------------------------------------

/// Rewrite constructs `mermaid-rs-renderer` doesn't support yet into close
/// equivalents (from mdr): `<br>` in labels, and bidirectional arrows.
fn preprocess(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        let line = line
            .replace("<br/>", " ")
            .replace("<br />", " ")
            .replace("<br>", " ")
            .replace("<-->", "---")
            .replace("x--x", "---")
            .replace("o--o", "---");
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Run `f` on the preprocessed source, then on the original if that fails.
/// Panics inside the renderer are turned into errors.
fn with_fallback<T>(source: &str, f: impl Fn(&str) -> Result<T, String>) -> Result<T, String> {
    let guarded = |src: &str| {
        catch_unwind(AssertUnwindSafe(|| f(src)))
            .unwrap_or_else(|_| Err("the diagram renderer crashed on this input".into()))
    };
    let preprocessed = preprocess(source);
    match guarded(&preprocessed) {
        Ok(value) => Ok(value),
        Err(_) if preprocessed.trim_end() != source.trim_end() => guarded(source),
        Err(e) => Err(e),
    }
}

/// Check a diagram's syntax without laying it out (fast).
pub(crate) fn validate(source: &str) -> Result<(), String> {
    if source.trim().is_empty() {
        return Err("the diagram is empty".into());
    }
    with_fallback(source, |src| {
        mermaid_rs_renderer::parse_mermaid_strict(src)
            .map(drop)
            .map_err(|e| e.to_string())
    })
}

/// Render a diagram to an SVG document.
pub(crate) fn render_svg(source: &str, theme: Theme) -> Result<String, String> {
    with_fallback(source, |src| {
        mermaid_rs_renderer::render_with_options(src, theme.options()).map_err(|e| e.to_string())
    })
}

// ----- finding diagrams in markdown -------------------------------------------

/// A fenced mermaid block: its byte range in the text and its source.
struct Block {
    range: Range<usize>,
    source: String,
}

fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut current: Option<Block> = None;
    for (event, range) in Parser::new_ext(text, crate::preview::parser_options()).into_offset_iter()
    {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if info.split_whitespace().next() == Some("mermaid") =>
            {
                current = Some(Block {
                    range,
                    source: String::new(),
                });
            }
            Event::Text(t) => {
                if let Some(block) = &mut current {
                    block.source.push_str(&t);
                }
            }
            Event::End(TagEnd::CodeBlock) => out.extend(current.take()),
            _ => {}
        }
    }
    out
}

/// Replace each mermaid block with what `replace` returns for its source
/// (`None` keeps the block as it is).
fn rewrite(text: &str, mut replace: impl FnMut(&str, &str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for block in blocks(text) {
        let original = &text[block.range.clone()];
        if let Some(replacement) = replace(&block.source, original) {
            out.push_str(&text[pos..block.range.start]);
            out.push_str(&replacement);
            pos = block.range.end;
        }
    }
    out.push_str(&text[pos..]);
    out
}

/// For the preview: diagrams become `mermaid://` images; invalid ones stay
/// as code, with the error above them.
pub(crate) fn rewrite_for_preview(text: &str, theme: Theme) -> String {
    if !text.contains("mermaid") {
        return text.to_owned();
    }
    rewrite(text, |source, original| {
        Some(match validate(source) {
            Ok(()) => format!("![Mermaid diagram]({})\n", register(source, theme)),
            Err(e) => format!(
                "> **Mermaid diagram error:** `{}`\n\n{original}",
                e.replace('`', "'").replace('\n', " ")
            ),
        })
    })
}

/// For HTML export: diagrams become inline SVG (light theme, which suits
/// both print and the page's light/dark styles); invalid ones stay as code.
pub(crate) fn rewrite_for_export(text: &str) -> String {
    let mut n = 0;
    rewrite(text, |source, _| {
        let svg = render_svg(source, Theme::Light).ok()?;
        n += 1;
        Some(format!(
            "\n<div class=\"mermaid\">{}</div>\n\n",
            prefix_ids(&svg, &format!("m{n}-"))
        ))
    })
}

/// Make element ids unique per diagram, so several can share a page.
fn prefix_ids(svg: &str, prefix: &str) -> String {
    static ID_REF: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r##"(\bid=")([^"]+)"|(url\(#)([^)]+)\)|(href="#)([^"]+)""##).unwrap()
    });
    ID_REF
        .replace_all(svg, |c: &regex::Captures<'_>| {
            let (lead, id, tail) = if let Some(m) = c.get(1) {
                (m.as_str(), &c[2], "\"")
            } else if let Some(m) = c.get(3) {
                (m.as_str(), &c[4], ")")
            } else {
                (&c[5], &c[6], "\"")
            };
            format!("{lead}{prefix}{id}{tail}")
        })
        .into_owned()
}

// ----- the egui loader ----------------------------------------------------------

#[derive(Debug, Clone)]
struct Job {
    source: String,
    theme: Theme,
}

#[derive(Debug, Default)]
struct Inner {
    /// Diagrams the preview has asked for, by key.
    jobs: HashMap<u64, Job>,
    /// Finished renders, by key.
    results: HashMap<u64, Result<Arc<[u8]>, String>>,
    /// Keys waiting to be rendered; the newest is rendered first.
    queue: VecDeque<u64>,
    /// Keys in the order they finished, for eviction.
    finished: VecDeque<u64>,
}

#[derive(Debug, Default)]
struct Store {
    inner: Mutex<Inner>,
    work: Condvar,
    waker: OnceLock<egui::Context>,
}

impl Store {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn store() -> &'static Store {
    static STORE: OnceLock<Store> = OnceLock::new();
    STORE.get_or_init(Store::default)
}

fn key(source: &str, theme: Theme) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut h);
    theme.hash(&mut h);
    h.finish()
}

fn uri(key: u64) -> String {
    format!("{SCHEME}{key:016x}.svg")
}

fn parse_uri(uri: &str) -> Option<u64> {
    let hex = uri.strip_prefix(SCHEME)?.strip_suffix(".svg")?;
    u64::from_str_radix(hex, 16).ok()
}

/// Remember a diagram for the loader and return its URI.
fn register(source: &str, theme: Theme) -> String {
    let k = key(source, theme);
    store().lock().jobs.entry(k).or_insert_with(|| Job {
        source: source.to_owned(),
        theme,
    });
    uri(k)
}

/// Install the `mermaid://` loader and start the render thread.
pub(crate) fn install(ctx: &egui::Context) {
    if store().waker.set(ctx.clone()).is_err() {
        return; // already installed
    }
    ctx.add_bytes_loader(Arc::new(Loader));
    let spawned = std::thread::Builder::new()
        .name("mermaid".into())
        .spawn(render_loop);
    if let Err(e) = spawned {
        log::warn!("can't start the Mermaid renderer: {e}");
    }
}

fn render_loop() {
    let store = store();
    loop {
        let (k, job) = {
            let mut inner = store.lock();
            loop {
                if let Some(k) = inner.queue.pop_back() {
                    if let Some(job) = inner.jobs.get(&k).cloned() {
                        break (k, job);
                    }
                } else {
                    inner = store
                        .work
                        .wait(inner)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            }
        };
        let result = render_svg(&job.source, job.theme).map(|svg| Arc::from(svg.into_bytes()));
        if let Err(e) = &result {
            log::debug!("mermaid render failed: {e}");
        }
        let evicted = {
            let mut inner = store.lock();
            inner.results.insert(k, result);
            inner.finished.push_back(k);
            let mut evicted = Vec::new();
            while inner.finished.len() > MAX_CACHED {
                if let Some(old) = inner.finished.pop_front() {
                    inner.results.remove(&old);
                    inner.jobs.remove(&old);
                    evicted.push(old);
                }
            }
            evicted
        };
        if let Some(ctx) = store.waker.get() {
            for old in evicted {
                ctx.forget_image(&uri(old));
            }
            ctx.request_repaint();
        }
    }
}

/// Serves `mermaid://<key>.svg` URIs.
struct Loader;

impl load::BytesLoader for Loader {
    fn id(&self) -> &'static str {
        "md::mermaid"
    }

    fn load(&self, _ctx: &egui::Context, uri: &str) -> load::BytesLoadResult {
        let Some(k) = parse_uri(uri) else {
            return Err(load::LoadError::NotSupported);
        };
        let store = store();
        let mut inner = store.lock();
        match inner.results.get(&k) {
            Some(Ok(svg)) => Ok(load::BytesPoll::Ready {
                size: None,
                bytes: load::Bytes::Shared(Arc::clone(svg)),
                mime: Some("image/svg+xml".into()),
            }),
            Some(Err(e)) => Err(load::LoadError::Loading(e.clone())),
            None if inner.jobs.contains_key(&k) => {
                if !inner.queue.contains(&k) {
                    inner.queue.push_back(k);
                    store.work.notify_one();
                }
                Ok(load::BytesPoll::Pending { size: None })
            }
            None => Err(load::LoadError::Loading("unknown diagram".into())),
        }
    }

    fn forget(&self, uri: &str) {
        if let Some(k) = parse_uri(uri) {
            store().lock().results.remove(&k);
        }
    }

    fn forget_all(&self) {
        store().lock().results.clear();
    }

    fn byte_size(&self) -> usize {
        store()
            .lock()
            .results
            .values()
            .map(|r| r.as_ref().map_or(0, |b| b.len()))
            .sum()
    }

    fn has_pending(&self) -> bool {
        !store().lock().queue.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::load::BytesLoader as _;

    const FLOW: &str = "flowchart LR\n  A[Start] --> B{Ok?}\n  B -->|Yes| C[Done]\n";

    #[test]
    fn renders_common_diagram_types() {
        for src in [
            FLOW,
            "sequenceDiagram\n  Alice->>Bob: Hello\n",
            "pie title Pets\n  \"Dogs\" : 3\n  \"Cats\" : 2\n",
            "classDiagram\n  Animal <|-- Duck\n",
            "stateDiagram-v2\n  [*] --> Still\n",
        ] {
            for theme in [Theme::Light, Theme::Dark] {
                let svg = render_svg(src, theme).unwrap_or_else(|e| panic!("{src}: {e}"));
                assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"));
            }
        }
    }

    #[test]
    fn unsupported_syntax_is_preprocessed() {
        validate("flowchart LR\n  A[one<br/>two] <--> B\n").expect("preprocessing makes it valid");
    }

    #[test]
    fn errors_are_reported_not_panicked() {
        assert!(validate("").is_err());
        assert!(validate("not mermaid at all %%%").is_err());
        assert!(validate("flowchart LR\n  A --> ").is_err());
        let _ = render_svg("\0\0\0", Theme::Light);
    }

    #[test]
    fn preview_replaces_valid_and_annotates_invalid_blocks() {
        let text = format!(
            "Before\n\n```mermaid\n{FLOW}```\n\n```mermaid\nnope %%%\n```\n\n```rust\nlet x = 1;\n```\nAfter\n"
        );
        let out = rewrite_for_preview(&text, Theme::Dark);
        assert!(out.contains("![Mermaid diagram](mermaid://"), "{out}");
        assert!(out.contains("> **Mermaid diagram error:**"), "{out}");
        assert!(
            out.contains("```mermaid\nnope %%%\n```"),
            "invalid source kept: {out}"
        );
        assert!(
            out.contains("```rust\nlet x = 1;\n```"),
            "other code untouched"
        );
        assert!(out.starts_with("Before") && out.ends_with("After\n"));
    }

    #[test]
    fn export_inlines_svg_with_unique_ids() {
        // Sequence diagrams reference their arrow markers by id.
        let seq = "sequenceDiagram\n  Alice->>Bob: Hello\n";
        let text = format!("```mermaid\n{seq}```\n\n```mermaid\n{seq}```\n");
        let out = rewrite_for_export(&text);
        assert_eq!(
            out.matches("<div class=\"mermaid\"><svg").count(),
            2,
            "{out}"
        );
        assert!(out.contains("id=\"m1-arrow-seq-0\"") && out.contains("id=\"m2-arrow-seq-0\""));
        assert!(
            out.contains("url(#m2-arrow-seq-0)"),
            "references follow their ids"
        );
        assert!(!out.contains("url(#arrow"), "no unprefixed references left");
        assert!(!out.contains("```mermaid"));
    }

    #[test]
    fn loader_renders_in_the_background() {
        let ctx = egui::Context::default();
        install(&ctx);
        let uri = register(FLOW, Theme::Light);
        let loader = Loader;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match loader.load(&ctx, &uri) {
                Ok(load::BytesPoll::Ready { bytes, mime, .. }) => {
                    assert_eq!(mime.as_deref(), Some("image/svg+xml"));
                    assert!(bytes.starts_with(b"<svg"));
                    break;
                }
                Ok(load::BytesPoll::Pending { .. }) => {
                    assert!(std::time::Instant::now() < deadline, "render timed out");
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(e) => panic!("{e}"),
            }
        }
        assert!(matches!(
            loader.load(&ctx, "mermaid://ffffffffffffffff.svg"),
            Err(load::LoadError::Loading(_))
        ));
        assert!(matches!(
            loader.load(&ctx, "file://x.svg"),
            Err(load::LoadError::NotSupported)
        ));
    }
}
