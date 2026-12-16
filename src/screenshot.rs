//! README screenshot helper (only built with `--features screenshot`).
//!
//! `MD_SCREENSHOT=out.png md file.md` renders a few frames, saves the window
//! contents to `out.png`, and exits.
//!
//! `MD_SCREENSHOT_DRAG=x1,y1,x2,y2` also drags the mouse between those
//! points (in points) before the capture, to show a text selection.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use eframe::egui::{self, ScreenshotCallback, ViewportCommand};

/// Frames and seconds to wait before capturing, so layout, highlighting and
/// fade-in animations settle.
const SETTLE_FRAMES: u32 = 10;
const SETTLE_SECS: f64 = 1.0;
/// Longest wait for images still loading (e.g. badges from the web).
const MAX_LOAD_SECS: f64 = 10.0;

pub(crate) fn tick(ctx: &egui::Context) {
    static FRAME: AtomicU32 = AtomicU32::new(0);
    static CAPTURED: AtomicBool = AtomicBool::new(false);
    let Ok(path) = std::env::var("MD_SCREENSHOT") else {
        return;
    };
    let n = FRAME.fetch_add(1, Ordering::Relaxed);
    let time = ctx.input(|i| i.time);
    let loading = ctx.has_pending_images() && time < MAX_LOAD_SECS;
    let settled = n >= SETTLE_FRAMES && time >= SETTLE_SECS && !loading;
    if !settled {
        ctx.request_repaint();
    } else if !CAPTURED.swap(true, Ordering::Relaxed) {
        let ctx2 = ctx.clone();
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(ScreenshotCallback::new(
            move |image| {
                if let Err(e) = save_png(&path, &image) {
                    eprintln!("md: screenshot failed: {e}");
                }
                ctx2.send_viewport_cmd(ViewportCommand::Close);
                ctx2.request_repaint();
            },
        )));
        ctx.request_repaint();
    }
}

/// Inject the `MD_SCREENSHOT_DRAG` mouse drag: press on frame 4, move on
/// frame 6, release on frame 8.
pub(crate) fn drag(raw: &mut egui::RawInput) {
    static FRAME: AtomicU32 = AtomicU32::new(0);
    let Ok(spec) = std::env::var("MD_SCREENSHOT_DRAG") else {
        return;
    };
    let v: Vec<f32> = spec
        .split(',')
        .filter_map(|n| n.trim().parse().ok())
        .collect();
    let [x1, y1, x2, y2] = v[..] else {
        return;
    };
    let (start, end) = (egui::pos2(x1, y1), egui::pos2(x2, y2));
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    match FRAME.fetch_add(1, Ordering::Relaxed) {
        3 => raw.events.push(egui::Event::PointerMoved(start)),
        4 => raw.events.push(button(start, true)),
        6 => raw.events.push(egui::Event::PointerMoved(end)),
        8 => raw.events.push(button(end, false)),
        _ => {}
    }
}

fn save_png(path: &str, image: &egui::ColorImage) -> Result<(), Box<dyn std::error::Error>> {
    let [w, h] = image.resolution();
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let rgba: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(egui::Color32::to_array)
        .collect();
    enc.write_header()?.write_image_data(&rgba)?;
    Ok(())
}
