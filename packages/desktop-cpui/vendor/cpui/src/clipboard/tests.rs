//! Tests of clipboard images: bitmaps as Windows keeps them read as the same pixels in PNG and
//! are written so, and PNG files are taken as they are.

use super::*;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// A 40-byte bitmap header.
fn header(width: i32, height: i32, bits: u16, compression: u32) -> Vec<u8> {
    let mut header = vec![0; 40];
    header[0..4].copy_from_slice(&40_u32.to_le_bytes());
    header[4..8].copy_from_slice(&width.to_le_bytes());
    header[8..12].copy_from_slice(&height.to_le_bytes());
    header[12..14].copy_from_slice(&1_u16.to_le_bytes());
    header[14..16].copy_from_slice(&bits.to_le_bytes());
    header[16..20].copy_from_slice(&compression.to_le_bytes());
    header
}

/// The bitmap `dib` as a clipboard image.
fn from_dib(dib: &[u8]) -> Option<ClipboardImage> {
    let (width, height, rgba) = dib_rgba(dib)?;
    ClipboardImage::from_rgba(width, height, rgba)
}

/// The size and RGBA pixels of a PNG.
fn decoded(png: &[u8]) -> ((u32, u32), Vec<u8>) {
    let (width, height, rgba) = cpui_render::png::decode(png, usize::MAX).unwrap();
    ((width, height), rgba)
}

#[test]
fn bitmaps_read_as_the_same_pixels_in_png() {
    // Each is 2 × 2: red and green on top, blue and white below.
    let colors = [RED, GREEN, BLUE, WHITE];
    let bgr = |[r, g, b, _]: [u8; 4]| [b, g, r];
    let bgr0 = |[r, g, b, _]: [u8; 4]| [b, g, r, 0];

    // 24 bits, bottom row first, each row padded to 4 bytes.
    let mut rows = header(2, 2, 24, BI_RGB);
    for row in [[BLUE, WHITE], [RED, GREEN]] {
        rows.extend(row.into_iter().flat_map(bgr).chain([0, 0]));
    }
    // 32 bits, top row first, the fourth byte left zero: opaque.
    let mut zero_alpha = header(2, -2, 32, BI_RGB);
    zero_alpha.extend(colors.into_iter().flat_map(bgr0));
    // 4 bits from a palette of 4, bottom row first.
    let mut palette = header(2, 2, 4, BI_RGB);
    palette[32..36].copy_from_slice(&4_u32.to_le_bytes());
    palette.extend(colors.into_iter().flat_map(bgr0));
    palette.extend([0x23, 0, 0, 0, 0x01, 0, 0, 0]);
    // 16 bits as 5, 6 and 5 with the masks after the header.
    let mut masked = header(2, -2, 16, BI_BITFIELDS);
    masked.extend([0xf800_u32, 0x07e0, 0x001f].into_iter().flat_map(u32::to_le_bytes));
    masked.extend([0xf800_u16, 0x07e0, 0x001f, 0xffff].into_iter().flat_map(u16::to_le_bytes));
    for dib in [rows, zero_alpha, palette, masked] {
        let image = from_dib(&dib).unwrap();
        assert_eq!(image.size(), (2, 2));
        assert_eq!(decoded(image.png()), ((2, 2), colors.concat()));
    }

    // A 124-byte header with an alpha mask keeps the alpha, also as Windows makes it from
    // another bitmap: with the color masks repeated after it.
    let mut alpha = header(1, 1, 32, BI_BITFIELDS);
    alpha[0..4].copy_from_slice(&124_u32.to_le_bytes());
    alpha.resize(124, 0);
    let masks = [0xff_0000_u32, 0xff00, 0xff, 0xff00_0000].map(u32::to_le_bytes);
    alpha[40..56].copy_from_slice(&masks.concat());
    let repeated = [&alpha[..], &masks[..3].concat()].concat();
    for dib in [alpha, repeated] {
        let image = from_dib(&[&dib[..], &[0, 0, 255, 128]].concat()).unwrap();
        assert_eq!(decoded(image.png()).1, [255, 0, 0, 128]);
    }

    // Compressed with run lengths: refused.
    assert_eq!(from_dib(&header(2, 2, 8, 1)), None);

    // A copied image reads back the same, alpha too.
    let translucent = [RED, GREEN, BLUE, [255, 255, 255, 128]].concat();
    assert_eq!(
        dib_rgba(&rgba_dib(2, 2, &translucent)),
        Some((2, 2, translucent))
    );
}

#[test]
fn png_files_are_taken_without_padding_and_refused_when_cut() {
    let dib = [header(1, 1, 24, BI_RGB), vec![0; 4]].concat();
    let png = from_dib(&dib).unwrap().into_png();
    let image = ClipboardImage::from_png([&png[..], &[0; 64]].concat()).unwrap();
    assert_eq!((image.size(), image.png()), ((1, 1), &png[..]));
    let cut = png[..png.len() - 1].to_vec();
    assert_eq!(ClipboardImage::from_png(cut), None);
    assert_eq!(ClipboardImage::from_png(b"GIF89a".to_vec()), None);
}
