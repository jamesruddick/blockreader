//! Draws SVG on the server, so the page only ever gets pixels and nothing in the file can run or load.

use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use image::RgbaImage;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{FontdbResolver, ImageHrefResolver, ImageKind, Options, Resolvers, Tree};

const MAX_TIME: Duration = Duration::from_secs(4);
/// A drawing cannot be stopped once started, so one that runs too long is left to finish on its own
/// thread. This caps how many can run at once.
const MAX_RUNNING: usize = 2;

static RUNNING: Mutex<usize> = Mutex::new(0);
static FREED: Condvar = Condvar::new();

struct Slot;

impl Slot {
    fn take(until: Instant) -> Option<Slot> {
        let running = RUNNING.lock().ok()?;
        let wait = until.saturating_duration_since(Instant::now());
        let (mut running, _) = FREED.wait_timeout_while(running, wait, |n| *n >= MAX_RUNNING).ok()?;
        if *running >= MAX_RUNNING {
            return None;
        }
        *running += 1;
        Some(Slot)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut running) = RUNNING.lock() {
            *running -= 1;
        }
        FREED.notify_one();
    }
}

/// Whether `data` could be SVG, checked before the slower parse.
fn looks_like(data: &[u8]) -> bool {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    data.trim_ascii_start().starts_with(b"<")
}

/// Embedded pictures are kept only if they pass the same limits as any other image. Files and other SVGs
/// are never loaded.
fn embedded(_: &str, data: Arc<Vec<u8>>, _: &Options, _: &Resolvers) -> Option<ImageKind> {
    use crate::file::FileType;
    if !crate::image::decodes(&data) {
        return None;
    }
    match FileType::identify(&data)? {
        FileType::Png => Some(ImageKind::PNG(data)),
        FileType::Jpeg => Some(ImageKind::JPEG(data)),
        FileType::Gif => Some(ImageKind::GIF(data)),
        FileType::WebP => Some(ImageKind::WEBP(data)),
        _ => None,
    }
}

fn fonts() -> &'static FontdbResolver {
    static FONTS: OnceLock<FontdbResolver> = OnceLock::new();
    FONTS.get_or_init(FontdbResolver::system)
}

/// Draws the SVG so its longest side is `side` pixels, or gives up after a few seconds.
pub fn render(data: &[u8], side: u32) -> Option<RgbaImage> {
    if !looks_like(data) {
        return None;
    }
    let until = Instant::now() + MAX_TIME;
    let slot = Slot::take(until)?;
    let (send, receive) = mpsc::sync_channel(1);
    let data = data.to_vec();
    let work = move || {
        let _slot = slot;
        let _ = send.send(draw(&data, side));
    };
    thread::Builder::new().name("svg".into()).spawn(work).ok()?;
    receive.recv_timeout(until.saturating_duration_since(Instant::now())).ok()?
}

fn draw(data: &[u8], side: u32) -> Option<RgbaImage> {
    let resolvers = Resolvers {
        image_href: ImageHrefResolver { resolve_data: Box::new(embedded), resolve_string: Box::new(|_, _, _| None) },
        font: fonts(),
    };
    let tree = Tree::from_data(data, &Options::default(), &resolvers).ok()?;
    let size = tree.size();
    let scale = side as f32 / size.width().max(size.height());
    let fit = |length: f32| ((length * scale).round() as u32).clamp(1, side);
    let mut pixmap = Pixmap::new(fit(size.width()), fit(size.height()))?;
    resvg::render(&tree, Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut pixels = pixmap.take();
    // tiny-skia keeps colors multiplied by alpha.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if alpha > 0 && alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    RgbaImage::from_raw(width, height, pixels)
}
