//! Minimal WAV writer (16-bit PCM) for exports and offline renders.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

/// Write interleaved samples (-1..1, clipped) as a 16-bit PCM WAV file.
pub fn write_i16(path: &Path, rate: u32, channels: u16, interleaved: &[f32]) -> io::Result<()> {
    let data_len = (interleaved.len() * 2) as u32;
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data_len).to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&1u16.to_le_bytes())?; // PCM
    w.write_all(&channels.to_le_bytes())?;
    w.write_all(&rate.to_le_bytes())?;
    w.write_all(&(rate * channels as u32 * 2).to_le_bytes())?;
    w.write_all(&(channels * 2).to_le_bytes())?;
    w.write_all(&16u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data_len.to_le_bytes())?;
    for &s in interleaved {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        w.write_all(&v.to_le_bytes())?;
    }
    w.flush()
}

/// Write planar stereo as a 16-bit WAV.
pub fn write_stereo(path: &Path, rate: u32, l: &[f32], r: &[f32]) -> io::Result<()> {
    let inter: Vec<f32> = l.iter().zip(r).flat_map(|(a, b)| [*a, *b]).collect();
    write_i16(path, rate, 2, &inter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_length_are_right() {
        let p = std::env::temp_dir().join(format!("palmsong-wav-{}.wav", std::process::id()));
        write_stereo(&p, 48_000, &[0.0, 0.5, -1.0], &[1.0, -0.5, 2.0]).unwrap();
        let b = std::fs::read(&p).unwrap();
        assert_eq!(&b[0..4], b"RIFF");
        assert_eq!(b.len(), 44 + 3 * 2 * 2);
        assert_eq!(u32::from_le_bytes(b[24..28].try_into().unwrap()), 48_000);
        // Second frame left = 0.5, right sample of the last frame clipped to 1.
        assert_eq!(i16::from_le_bytes(b[48..50].try_into().unwrap()), 16384);
        assert_eq!(i16::from_le_bytes(b[54..56].try_into().unwrap()), 32767);
        let _ = std::fs::remove_file(p);
    }
}
