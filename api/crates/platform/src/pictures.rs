//! Decode from untrusted bytes on a bounded blocking worker. Only pixels cross
//! into the new WebP. Metadata, filenames and original chunks never do.
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, imageops::FilterType};
use std::io::Cursor;
use tokio::sync::Semaphore;

static JOBS: Semaphore = Semaphore::const_new(5);
static RUNNING: Semaphore = Semaphore::const_new(1);

#[derive(Debug)]
pub enum Error {
    /// Too many pictures at once.
    Busy,
    Unreadable,
    TooManyPixels,
}

pub async fn webp_with_size(bytes: Vec<u8>, max_side: u32) -> Result<(Vec<u8>, u32, u32), Error> {
    let waiting = JOBS.try_acquire().map_err(|_| Error::Busy)?;
    let running = RUNNING.acquire().await.map_err(|_| Error::Busy)?;
    tokio::task::spawn_blocking(move || {
        let _held = (waiting, running);
        encode(&bytes, max_side)
    })
    .await
    .map_err(|_| Error::Busy)?
}

fn encode(bytes: &[u8], max_side: u32) -> Result<(Vec<u8>, u32, u32), Error> {
    let format = image::guess_format(bytes).map_err(|_| Error::Unreadable)?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Gif
    ) || !(1..=2048).contains(&max_side)
    {
        return Err(Error::Unreadable);
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(208 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| Error::Unreadable)?;
    let (w, h) = decoder.dimensions();
    let max_pixels = std::env::var("IMG_MAX_DECODE_PIXELS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(40_000_000);
    if w == 0
        || h == 0
        || u64::from(w) * u64::from(h) > max_pixels
        || decoder.total_bytes() > 160_000_000
    {
        return Err(Error::TooManyPixels);
    }
    let orientation = decoder.orientation().map_err(|_| Error::Unreadable)?;
    let mut photo = DynamicImage::from_decoder(decoder).map_err(|_| Error::Unreadable)?;
    if w.max(h) > max_side {
        photo = photo.resize(max_side, max_side, FilterType::Triangle);
    }
    photo.apply_orientation(orientation);
    let pixels = photo.into_rgba8();
    webp::Encoder::from_rgba(&pixels, pixels.width(), pixels.height())
        .encode_simple(false, 85.)
        .map(|b| (b.to_vec(), pixels.width(), pixels.height()))
        .map_err(|_| Error::Unreadable)
}

// Preserve frame data, timing and loop count. Drop comments, arbitrary
// application extensions, text and bytes following the trailer.
pub(crate) fn clean_gif(bytes: &[u8]) -> Option<Vec<u8>> {
    if !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return None;
    }
    let side = |offset: usize| -> Option<u32> {
        Some(u32::from(u16::from_le_bytes(
            bytes.get(offset..offset + 2)?.try_into().ok()?,
        )))
    };
    let (w, h) = (side(6)?, side(8)?);
    if w == 0 || h == 0 || w.max(h) > 16384 || w * h > 40_000_000 {
        return None;
    }
    let colors = |flags: u8| {
        if flags & 128 == 0 {
            0
        } else {
            6usize << (flags & 7)
        }
    };
    let mut i = 13 + colors(*bytes.get(10)?);
    let mut result = bytes.get(..i)?.to_vec();
    let mut frames = false;
    while i < bytes.len() && bytes[i] != 0x3b {
        let start = i;
        let image = bytes[i] == 0x2c;
        if image {
            let (fw, fh) = (side(i + 5)?, side(i + 7)?);
            if fw == 0 || fh == 0 || side(i + 1)? + fw > w || side(i + 3)? + fh > h {
                return None;
            }
            i += 11 + colors(*bytes.get(i + 9)?);
            frames = true;
        } else if bytes[i] == 0x21 {
            i += 2;
        } else {
            return None;
        }
        loop {
            let n = usize::from(*bytes.get(i)?);
            i += 1 + n;
            if n == 0 {
                break;
            }
        }
        let block = &bytes[start..i];
        let timing = block.len() == 8 && block[1] == 0xf9 && block[2] == 4;
        let looping = block.len() == 19
            && block[1] == 0xff
            && block[2] == 11
            && matches!(&block[3..14], b"NETSCAPE2.0" | b"ANIMEXTS1.0")
            && block[14..16] == [3, 1];
        if image || timing || looping {
            result.extend_from_slice(block);
        }
    }
    if bytes.get(i) != Some(&0x3b) {
        return None;
    }
    result.push(0x3b);
    frames.then_some(result)
}

// A WebP made from pixels must not be lossy-encoded again when hiding it.
// Reject a metadata chunk, inconsistent lengths, or any trailing bytes.
fn pixels_only(bytes: &[u8]) -> bool {
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WEBP") {
        return false;
    }
    let length = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
    if length(4) != bytes.len() - 8 {
        return false;
    }
    let mut at = 12;
    let mut frame = false;
    while at + 8 <= bytes.len() {
        match &bytes[at..at + 4] {
            b"VP8 " | b"VP8L" => frame = true,
            b"VP8X" | b"ALPH" => {}
            _ => return false,
        }
        let size = length(at + 4);
        at += 8 + size + (size % 2);
    }
    at == bytes.len() && frame
}

/// A picture with nothing but its pixels, the ending of its type, and whether it was so
/// already.
pub async fn clean_bytes(raw: Vec<u8>) -> Result<(Vec<u8>, &'static str, bool), Error> {
    if raw.starts_with(b"GIF87a") || raw.starts_with(b"GIF89a") {
        let stripped = clean_gif(&raw).ok_or(Error::Unreadable)?;
        let unchanged = stripped == raw;
        Ok((stripped, "gif", unchanged))
    } else if pixels_only(&raw) {
        Ok((raw, "webp", true))
    } else {
        Ok((webp_with_size(raw, 2048).await?.0, "webp", false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn animated_picture_has_a_bounded_static_variant() {
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(8, 8)
            .write_to(&mut bytes, ImageFormat::Gif)
            .unwrap();
        let mut raw = bytes.into_inner();
        let cleaned = clean_gif(&raw).unwrap();
        let (_, w, h) = webp_with_size(cleaned, 4).await.ok().unwrap();
        assert_eq!((w, h), (4, 4));
        raw[6..10].fill(255);
        assert!(clean_gif(&raw).is_none());
    }
    #[tokio::test]
    async fn bounded_new_pixels_no_trailing_data() {
        let mut image = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(12, 8)
            .write_to(&mut image, ImageFormat::Png)
            .unwrap();
        let mut bytes = image.into_inner();
        bytes.extend_from_slice(b"private-comment");
        let (clean, _, _) = webp_with_size(bytes, 6).await.ok().unwrap();
        assert_eq!(image::guess_format(&clean).unwrap(), ImageFormat::WebP);
        assert!(!clean.windows(15).any(|w| w == b"private-comment"));
        let decoded = image::load_from_memory(&clean).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (6, 4));
        assert!(webp_with_size(b"wrong".to_vec(), 6).await.is_err());
    }
    #[tokio::test]
    async fn webp_bounds_and_unknown_chunks_require_reencoding() {
        let mut raw = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(16, 16)
            .write_to(&mut raw, image::ImageFormat::Png)
            .unwrap();
        let (mut bytes, _, _) = webp_with_size(raw.into_inner(), 16).await.ok().unwrap();
        assert!(pixels_only(&bytes));
        assert!(!pixels_only(&bytes[..bytes.len() - 1]));
        bytes.extend_from_slice(b"EXIF\x04\x00\x00\x00test");
        assert!(!pixels_only(&bytes));
        let size = (bytes.len() - 8) as u32;
        bytes[4..8].copy_from_slice(&size.to_le_bytes());
        assert!(!pixels_only(&bytes));
    }
}
