//! L0: Pyrite's application icon. The window shows it (Alt-Tab, the task bar, the title bar); the packages carry it as files: PNG for Linux's icon themes and the AppImage, ICO for
//! Windows, ICNS for macOS (`cargo xtask package`). No workspace dependency.
//!
//! ICO and ICNS are containers: each holds the icon at several sizes, here as PNG images (ICO
//! takes them since Windows Vista, ICNS since Mac OS X 10.7).

#![warn(missing_docs)]

mod raster;

pub use raster::{MAX_SIZE, adaptive_foreground, rgba};

/// The icon `size` × `size` (clamped as [`rgba`] does) as a PNG file.
pub fn png(size: u32) -> Result<Vec<u8>, String> {
    encode(rgba(size))
}

/// Android's adaptive icon's foreground ([`adaptive_foreground`]) as a PNG file.
pub fn adaptive_png(size: u32) -> Result<Vec<u8>, String> {
    encode(adaptive_foreground(size))
}

/// RGBA pixels, `side` × `side`, as a PNG file.
fn encode((pixels, side): (Vec<u8>, u32)) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, side, side);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    let mut writer = encoder.write_header().map_err(|e| format!("PNG: {e}"))?;
    writer.write_image_data(&pixels).map_err(|e| format!("PNG: {e}"))?;
    writer.finish().map_err(|e| format!("PNG: {e}"))?;
    Ok(out)
}

/// The sizes in the Windows icon: the shell picks the nearest (lists, tiles, the task bar at
/// every scale).
pub const ICO_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

/// The Windows icon (`.ico`): a directory of the [`ICO_SIZES`], each a PNG.
pub fn ico() -> Result<Vec<u8>, String> {
    let images = ICO_SIZES.iter().map(|&s| png(s).map(|p| (s, p))).collect::<Result<Vec<_>, _>>()?;
    let count = u16::try_from(images.len()).map_err(|_| "ICO: too many images".to_string())?;
    let mut out = Vec::new();
    // ICONDIR: reserved, type 1 (icon), count.
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (size, data) in &images {
        // 256 is written 0: the byte can't hold it.
        let side = u8::try_from(*size).unwrap_or(0);
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // colour planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&len32(data.len())?.to_le_bytes());
        out.extend_from_slice(&len32(offset)?.to_le_bytes());
        offset += data.len();
    }
    for (_, data) in &images {
        out.extend_from_slice(data);
    }
    Ok(out)
}

/// The macOS icon's entries: the type of each, and its side in pixels (`@2x` types hold twice
/// the points they name).
pub const ICNS_TYPES: [(&[u8; 4], u32); 9] = [
    (b"icp4", 16),
    (b"icp5", 32),
    (b"ic11", 32),
    (b"icp6", 64),
    (b"ic12", 64),
    (b"ic07", 128),
    (b"ic08", 256),
    (b"ic13", 256),
    (b"ic09", 512),
];

/// The macOS icon (`.icns`): the [`ICNS_TYPES`], each a PNG; lengths are big-endian and count
/// their own 8-byte header.
pub fn icns() -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    for (kind, size) in ICNS_TYPES {
        let data = png(size)?;
        body.extend_from_slice(kind);
        body.extend_from_slice(&len32(data.len() + 8)?.to_be_bytes());
        body.extend_from_slice(&data);
    }
    let mut out = Vec::with_capacity(body.len() + 8);
    out.extend_from_slice(b"icns");
    out.extend_from_slice(&len32(body.len() + 8)?.to_be_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

fn len32(n: usize) -> Result<u32, String> {
    u32::try_from(n).map_err(|_| format!("icon file too large: {n} bytes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

    fn u16le(b: &[u8], at: usize) -> usize {
        usize::from(u16::from_le_bytes([b[at], b[at + 1]]))
    }
    fn u32le(b: &[u8], at: usize) -> usize {
        u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
    }
    fn u32be(b: &[u8], at: usize) -> usize {
        u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
    }

    #[test]
    fn a_png_of_the_size_asked() {
        let file = png(48).unwrap();
        assert!(file.starts_with(PNG_MAGIC));
        // IHDR: width and height, big-endian, after the magic, the chunk's length and type.
        assert_eq!((u32be(&file, 16), u32be(&file, 20)), (48, 48));
    }

    #[test]
    fn the_windows_icon_lists_every_size_and_points_at_its_png() {
        let file = ico().unwrap();
        assert_eq!(&file[..4], &[0, 0, 1, 0]);
        assert_eq!(u16le(&file, 4), ICO_SIZES.len());
        for (i, size) in ICO_SIZES.iter().enumerate() {
            let entry = 6 + 16 * i;
            let side = if *size == 256 { 0 } else { *size as u8 };
            assert_eq!((file[entry], file[entry + 1]), (side, side));
            let (len, at) = (u32le(&file, entry + 8), u32le(&file, entry + 12));
            assert!(file[at..at + len].starts_with(PNG_MAGIC));
            assert_eq!(u32be(&file, at + 16) as u32, *size);
        }
    }

    #[test]
    fn the_macos_icon_chains_its_entries_to_the_end() {
        let file = icns().unwrap();
        assert_eq!(&file[..4], b"icns");
        assert_eq!(u32be(&file, 4), file.len());
        let mut at = 8;
        let mut seen = Vec::new();
        while at < file.len() {
            let len = u32be(&file, at + 4);
            assert!(file[at + 8..at + len].starts_with(PNG_MAGIC));
            seen.push((file[at..at + 4].to_vec(), u32be(&file, at + 8 + 16) as u32));
            at += len;
        }
        assert_eq!(at, file.len());
        let expected: Vec<_> = ICNS_TYPES.iter().map(|(k, s)| (k.to_vec(), *s)).collect();
        assert_eq!(seen, expected);
    }
}
