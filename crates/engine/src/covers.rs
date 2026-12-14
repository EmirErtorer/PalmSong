//! Cover art kept for the library. A cover is named after the hash of the
//! art as found in the song, so songs sharing art share one file:
//! `<key>.jpg` or `<key>.png` is the art as it was, `<key>-600.jpg` (or
//! `.png` when it has see-through parts) the shrunk copy. With shrinking on,
//! art bigger than 600 px is kept as the shrunk copy only; smaller art is
//! kept as it was. Art that can't be read as an image is kept as it was.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use image::{codecs::jpeg::JpegEncoder, imageops::FilterType, DynamicImage, ImageFormat, ImageReader};

/// Longest side of a shrunk cover: a big album card on a Retina screen.
pub const MAX_SIDE: u32 = 600;
const QUALITY: u8 = 85;
const SHRUNK: &str = "-600";

static SHRINK: AtomicBool = AtomicBool::new(false);

pub fn set_shrink(on: bool) {
    SHRINK.store(on, Ordering::Relaxed);
}

pub fn shrink_on() -> bool {
    SHRINK.load(Ordering::Relaxed)
}

/// The name every cover of this art starts with.
pub fn key(data: &[u8]) -> String {
    blake3::hash(data).to_hex()[..20].to_string()
}

/// True for a shrunk copy's file name.
pub fn is_shrunk(path: &Path) -> bool {
    path.file_stem().is_some_and(|s| s.to_string_lossy().ends_with(SHRUNK))
}

fn original_name(dir: &Path, key: &str, mime: &str) -> PathBuf {
    dir.join(format!("{key}.{}", if mime.contains("png") { "png" } else { "jpg" }))
}

/// Save the art found in a song, as the setting says, and give its file.
pub fn save(dir: &Path, data: &[u8], mime: &str) -> Option<PathBuf> {
    save_as(dir, data, mime, shrink_on())
}

fn save_as(dir: &Path, data: &[u8], mime: &str, shrink: bool) -> Option<PathBuf> {
    let key = key(data);
    std::fs::create_dir_all(dir).ok()?;
    if shrink {
        if let Some(p) = existing_shrunk(dir, &key) {
            return Some(p);
        }
        if let Some(p) = write_shrunk(dir, &key, data) {
            return Some(p);
        }
    }
    let p = original_name(dir, &key, mime);
    if !p.exists() {
        write_atomic(&p, data).ok()?;
    }
    Some(p)
}

/// Shrink a full-size cover already kept: gives the shrunk copy's file, or
/// None when it's small enough or isn't an image this can read (it stays).
pub fn shrink_file(path: &Path) -> Option<PathBuf> {
    if is_shrunk(path) {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    let key = key(&data);
    let dir = path.parent()?;
    existing_shrunk(dir, &key).or_else(|| write_shrunk(dir, &key, &data))
}

fn existing_shrunk(dir: &Path, key: &str) -> Option<PathBuf> {
    ["jpg", "png"].iter().map(|e| dir.join(format!("{key}{SHRUNK}.{e}"))).find(|p| p.exists())
}

/// The shrunk copy, written when the art is bigger than MAX_SIDE.
fn write_shrunk(dir: &Path, key: &str, data: &[u8]) -> Option<PathBuf> {
    let reader = ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if w.max(h) <= MAX_SIDE {
        return None;
    }
    let img = image::load_from_memory(data).ok()?;
    let small = img.resize(MAX_SIDE, MAX_SIDE, FilterType::Lanczos3);
    let (bytes, ext) = encode(&small)?;
    let p = dir.join(format!("{key}{SHRUNK}.{ext}"));
    write_atomic(&p, &bytes).ok()?;
    Some(p)
}

fn encode(img: &DynamicImage) -> Option<(Vec<u8>, &'static str)> {
    let mut buf = Vec::new();
    let see_through = img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p.0[3] < 255);
    if see_through {
        img.write_to(&mut std::io::Cursor::new(&mut buf), ImageFormat::Png).ok()?;
        Some((buf, "png"))
    } else {
        JpegEncoder::new_with_quality(&mut buf, QUALITY).encode_image(&img.to_rgb8()).ok()?;
        Some((buf, "jpg"))
    }
}

// Never leave half a file where the app looks for covers.
fn write_atomic(p: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    fn jpeg(side: u32) -> Vec<u8> {
        let img = RgbImage::from_fn(side, side, |x, y| Rgb([(x % 256) as u8, (y % 256) as u8, 90]));
        let mut b = Vec::new();
        JpegEncoder::new_with_quality(&mut b, 95).encode_image(&img).unwrap();
        b
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("palmsong-covers-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn off_keeps_the_art_as_it_was() {
        let d = dir("off");
        let data = jpeg(1000);
        let p = save_as(&d, &data, "image/jpeg", false).unwrap();
        assert!(!is_shrunk(&p));
        assert_eq!(std::fs::read(&p).unwrap(), data);
    }

    #[test]
    fn big_art_is_shrunk_small_art_is_kept_and_sharing_still_works() {
        let d = dir("on");
        let big = jpeg(1200);
        let small = jpeg(400);
        let a = save_as(&d, &big, "image/jpeg", true).unwrap();
        let b = save_as(&d, &big, "image/jpeg", true).unwrap();
        let c = save_as(&d, &small, "image/jpeg", true).unwrap();
        assert!(is_shrunk(&a));
        assert_eq!(a, b, "the same art gives the same file");
        let img = image::open(&a).unwrap();
        assert_eq!((img.width(), img.height()), (600, 600));
        assert!(std::fs::metadata(&a).unwrap().len() < big.len() as u64);
        assert!(!is_shrunk(&c));
        assert_eq!(std::fs::read(&c).unwrap(), small);
        // Turning it on later shrinks what was kept full size.
        let full = save_as(&d, &jpeg(900), "image/jpeg", false).unwrap();
        let s = shrink_file(&full).unwrap();
        assert!(is_shrunk(&s));
        assert!(shrink_file(&c).is_none(), "small art stays");
        assert!(shrink_file(&s).is_none(), "shrunk art isn't shrunk again");
    }

    #[test]
    fn see_through_art_stays_png_and_broken_art_is_kept() {
        let d = dir("alpha");
        let img = RgbaImage::from_fn(800, 800, |x, _| Rgba([200, 10, 10, if x < 400 { 0 } else { 255 }]));
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), ImageFormat::Png).unwrap();
        let full = save_as(&d, &png, "image/png", false).unwrap();
        let s = shrink_file(&full).unwrap();
        assert_eq!(s.extension().unwrap(), "png");
        let junk = b"not a picture at all".to_vec();
        let j = save_as(&d, &junk, "image/jpeg", true).unwrap();
        assert!(shrink_file(&j).is_none());
        assert_eq!(std::fs::read(&j).unwrap(), junk);
    }
}
