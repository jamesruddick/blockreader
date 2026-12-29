//! Decodes images from the chain defensively: capped size, memory and time.

use std::io::{self, BufRead, Cursor, Read, Seek, SeekFrom};
use std::time::{Duration, Instant};

use image::{DynamicImage, ImageFormat, ImageReader, Limits, imageops::FilterType};

use crate::svg;

const MAX_SIDE: u32 = 8192;
const MAX_ALLOC: u64 = 192 * 1024 * 1024;
const MAX_TIME: Duration = Duration::from_secs(4);
/// Longest side of a preview. Small enough that detail is gone before it leaves the server.
const PREVIEW_SIDE: u32 = 20;

struct Deadline<'a> {
    inner: Cursor<&'a [u8]>,
    until: Instant,
}

impl Deadline<'_> {
    fn check(&self) -> io::Result<()> {
        match Instant::now() > self.until {
            true => Err(io::Error::other("the image took too long to decode")),
            false => Ok(()),
        }
    }
}

impl Read for Deadline<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        self.inner.read(buf)
    }
}

impl BufRead for Deadline<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.check()?;
        self.inner.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        self.inner.consume(amount);
    }
}

impl Seek for Deadline<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to)
    }
}

fn format(data: &[u8]) -> Option<ImageFormat> {
    use crate::file::FileType;
    match FileType::identify(data)? {
        FileType::Png => Some(ImageFormat::Png),
        FileType::Jpeg => Some(ImageFormat::Jpeg),
        FileType::Gif => Some(ImageFormat::Gif),
        FileType::WebP => Some(ImageFormat::WebP),
        FileType::Avif => Some(ImageFormat::Avif),
        _ => None,
    }
}

fn decode(data: &[u8]) -> Option<DynamicImage> {
    let source = Deadline { inner: Cursor::new(data), until: Instant::now() + MAX_TIME };
    let format = format(data)?;
    if format == ImageFormat::Avif && !crate::avif::fits(data, MAX_SIDE) {
        return None;
    }
    let mut reader = ImageReader::with_format(source, format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    reader.decode().ok()
}

/// Longest side an SVG is drawn at for the page.
const SVG_SIDE: u32 = 1200;

/// What the page may show and its type: the image itself once it decodes, or an SVG drawn as a PNG.
pub fn shown(data: Vec<u8>) -> Option<(Vec<u8>, &'static str)> {
    match format(&data) {
        Some(format) => decodes(&data).then(|| (data, format.to_mime_type())),
        None => Some((png(DynamicImage::ImageRgba8(svg::render(&data, SVG_SIDE)?))?, "image/png")),
    }
}

pub fn decodes(data: &[u8]) -> bool {
    decode(data).is_some()
}

/// A tiny PNG that the page scales up and blurs.
pub fn preview(data: &[u8]) -> Option<Vec<u8>> {
    let small = match format(data) {
        Some(_) => decode(data)?.resize(PREVIEW_SIDE, PREVIEW_SIDE, FilterType::Triangle),
        None => DynamicImage::ImageRgba8(svg::render(data, PREVIEW_SIDE)?),
    };
    png(DynamicImage::ImageRgba8(small.to_rgba8()))
}

fn png(image: DynamicImage) -> Option<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, ImageFormat::Png).ok()?;
    Some(out.into_inner())
}
