//! Cover art kept for the library, named after the hash of the art in the song, so songs share
//! files: `<key>.jpg` or `.png` as it was, `<key>-600.jpg` (`.png` if see-through) shrunk. With
//! shrinking on, art over 600 px is kept as the shrunk copy only. Art that can't be read as an
//! image is kept as it was.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use image::{DynamicImage, ImageFormat, ImageReader, codecs::jpeg::JpegEncoder, imageops::FilterType};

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

/// Where the small copies of the covers in `dir` are.
pub fn small_dir(dir: &Path) -> PathBuf {
    dir.join("small")
}

/// The cover this small copy was made from, by its name without the ending.
pub fn small_of(small: &Path) -> Option<String> {
    Some(small.file_stem()?.to_str()?.rsplit_once('-')?.0.to_string())
}

/// A cover at most `side` across, as a file's bytes: kept once it's made. A cover that's small
/// already, or can't be read as an image, comes as it is.
pub fn small(cover: &Path, side: u32) -> Option<Vec<u8>> {
    let dir = small_dir(cover.parent()?);
    let name =
        |ext: &str| dir.join(format!("{}-{side}.{ext}", cover.file_stem().unwrap_or_default().to_string_lossy()));
    if let Some(b) = ["jpg", "png"].iter().find_map(|e| std::fs::read(name(e)).ok()) {
        return Some(b);
    }
    let data = std::fs::read(cover).ok()?;
    let made = || {
        let (w, h) =
            ImageReader::new(std::io::Cursor::new(&data)).with_guessed_format().ok()?.into_dimensions().ok()?;
        if w.max(h) <= side {
            return None;
        }
        encode(&image::load_from_memory(&data).ok()?.resize(side, side, FilterType::CatmullRom))
    };
    let Some((bytes, ext)) = made() else { return Some(data) };
    let _ = std::fs::create_dir_all(&dir);
    let _ = write_atomic(&name(ext), &bytes);
    Some(bytes)
}

/// The cover as it lies behind the lyrics: blurred, dark and with stronger colours. Made once, so
/// that the graphics card doesn't blur it again for every frame.
pub fn backdrop(cover: &Path) -> Option<Vec<u8>> {
    const SIDE: u32 = 192;
    let dir = small_dir(cover.parent()?);
    let kept = dir.join(format!("{}-backdrop.png", cover.file_stem()?.to_string_lossy()));
    if let Ok(b) = std::fs::read(&kept) {
        return Some(b);
    }
    let img = image::open(cover).ok()?.thumbnail(SIDE, SIDE).to_rgb8();
    let mut soft = image::imageops::blur(&img, SIDE as f32 * 0.05);
    for p in soft.pixels_mut() {
        let [r, g, b] = p.0.map(f32::from);
        let grey = 0.213 * r + 0.715 * g + 0.072 * b;
        p.0 = [r, g, b].map(|c| ((grey + (c - grey) * 1.5).clamp(0.0, 255.0) * 0.45).round() as u8);
    }
    let mut out = Vec::new();
    soft.write_to(&mut std::io::Cursor::new(&mut out), ImageFormat::Png).ok()?;
    let _ = std::fs::create_dir_all(&dir);
    let _ = write_atomic(&kept, &out);
    Some(out)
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

/// Biggest picture file taken as a playlist cover.
pub const MAX_CHOSEN_BYTES: u64 = 40 << 20;
/// Biggest side of a picture taken as a playlist cover (bigger ones would
/// take a lot of memory to open).
const MAX_CHOSEN_SIDE: u32 = 12_000;

/// How big a JPEG or PNG is, across and down, without opening all of it.
pub fn picture_size(data: &[u8]) -> Option<(u32, u32)> {
    ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok()?.into_dimensions().ok()
}

/// A picture someone chose as a cover: checked to really be a JPEG or PNG, cut to a square, made
/// `MAX_SIDE` across at most, and kept in `dir` under the hash of what was written. The error
/// says what's wrong, for the person.
pub fn save_chosen(dir: &Path, data: &[u8]) -> Result<PathBuf, String> {
    if data.len() as u64 > MAX_CHOSEN_BYTES {
        return Err(format!("That picture is too big (over {} MB).", MAX_CHOSEN_BYTES >> 20));
    }
    let reader = ImageReader::new(std::io::Cursor::new(data))
        .with_guessed_format()
        .map_err(|_| "That file couldn't be read.".to_string())?;
    match reader.format() {
        // A JPEG cut short still opens, grey where it stops: a whole one
        // ends with its end mark (some have a little after it).
        Some(ImageFormat::Jpeg) => {
            let tail = &data[data.len().saturating_sub(64 << 10)..];
            if !tail.windows(2).any(|w| w == [0xFF, 0xD9]) {
                return Err("That picture is damaged and can't be opened.".into());
            }
        }
        Some(ImageFormat::Png) => {}
        _ => return Err("That file isn't a JPEG or PNG picture.".into()),
    }
    let (w, h) = reader.into_dimensions().map_err(|_| "That picture is damaged and can't be opened.".to_string())?;
    if w == 0 || h == 0 || w.max(h) > MAX_CHOSEN_SIDE {
        return Err(format!("That picture is too large ({w} × {h}); pick one under {MAX_CHOSEN_SIDE} pixels across."));
    }
    let img = image::load_from_memory(data).map_err(|_| "That picture is damaged and can't be opened.".to_string())?;
    let side = w.min(h).min(MAX_SIDE);
    let square = img.resize_to_fill(side, side, FilterType::Lanczos3);
    let (bytes, ext) = encode(&square).ok_or("That picture couldn't be saved.")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't save the cover: {e}"))?;
    let p = dir.join(format!("{}.{ext}", key(&bytes)));
    if !p.exists() {
        write_atomic(&p, &bytes).map_err(|e| format!("Couldn't save the cover: {e}"))?;
    }
    Ok(p)
}

// Never leave half a file where the app looks for covers.
pub fn write_atomic(p: &Path, data: &[u8]) -> std::io::Result<()> {
    // Two threads may write the same cover.
    let tmp = p.with_extension(format!("{:?}.tmp", std::thread::current().id()));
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

    #[test]
    fn chosen_covers() {
        let d = dir("chosen");
        // A big photo: a square of MAX_SIDE.
        let wide = RgbImage::from_fn(1600, 900, |x, _| Rgb([(x % 256) as u8, 10, 10]));
        let mut b = Vec::new();
        JpegEncoder::new_with_quality(&mut b, 90).encode_image(&wide).unwrap();
        let p = save_chosen(&d, &b).unwrap();
        assert_eq!(image::image_dimensions(&p).unwrap(), (MAX_SIDE, MAX_SIDE));
        assert_eq!(p.extension().unwrap(), "jpg");
        // The same picture again is the same file.
        assert_eq!(save_chosen(&d, &b).unwrap(), p);
        // Small pictures aren't blown up; see-through stays PNG.
        let clear = RgbaImage::from_fn(120, 80, |x, _| Rgba([200, 0, 0, if x < 60 { 0 } else { 255 }]));
        let mut c = Vec::new();
        DynamicImage::ImageRgba8(clear).write_to(&mut std::io::Cursor::new(&mut c), ImageFormat::Png).unwrap();
        let q = save_chosen(&d, &c).unwrap();
        assert_eq!(q.extension().unwrap(), "png");
        assert_eq!(image::image_dimensions(&q).unwrap(), (80, 80));
        // Not pictures, broken ones, and ones too big.
        assert!(save_chosen(&d, b"hello, this is text").unwrap_err().contains("isn't a JPEG or PNG"));
        assert!(save_chosen(&d, &[]).is_err());
        assert!(save_chosen(&d, &b[..b.len() / 3]).unwrap_err().contains("damaged"));
        assert!(save_chosen(&d, &vec![0u8; (MAX_CHOSEN_BYTES + 1) as usize]).unwrap_err().contains("too big"));
        let _ = std::fs::remove_dir_all(&d);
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
    fn small_copies() {
        let d = dir("small");
        let p = save_as(&d, &jpeg(1000), "image/jpeg", false).unwrap();
        let s = small(&p, 120).unwrap();
        assert_eq!(image::load_from_memory(&s).unwrap().width(), 120);
        let kept: Vec<_> = std::fs::read_dir(small_dir(&d)).unwrap().flatten().map(|e| e.path()).collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(small_of(&kept[0]).unwrap(), p.file_stem().unwrap().to_str().unwrap());
        assert_eq!(small(&p, 120).unwrap(), s, "read back");
        assert_eq!(small(&p, 2000).unwrap(), std::fs::read(&p).unwrap(), "never bigger");
        let junk = save_as(&d, b"not a picture", "image/jpeg", false).unwrap();
        assert_eq!(small(&junk, 120).unwrap(), b"not a picture");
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
