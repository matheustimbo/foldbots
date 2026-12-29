//! What a file is, by its bytes alone: neither its name nor what anybody says of it counts. Nothing here decodes a
//! picture. It reads how large one says it is, so that nobody begins to draw one that takes too much.

use client_contract::bounds::{FILE_BYTES_MAX, PICTURE_PIXELS_MAX, PICTURE_SIDE_MAX};
use client_contract::{FileMissing, Picture, Text, Uint64};

/// How wide and high a picture of one kind says it is. None when the bytes are not of that kind.
type Reads = fn(&[u8]) -> Option<(u32, u32)>;

/// The picture these bytes are, or why they are none that is shown.
///
/// The list is short on purpose: JPEG, PNG, GIF and WebP. An SVG is a document with scripts and addresses in it, and
/// is no picture here.
pub fn read(bytes: &[u8]) -> Result<Picture, FileMissing> {
    if bytes.len() > FILE_BYTES_MAX {
        return Err(FileMissing::TooLarge);
    }
    let read: &[(&str, Reads)] = &[
        ("image/png", png),
        ("image/jpeg", jpeg),
        ("image/gif", gif),
        ("image/webp", webp),
    ];
    let found = read
        .iter()
        .find_map(|(kind, size)| size(bytes).map(|size| (*kind, size)));
    let Some((kind, (width, height))) = found.filter(|(_, (w, h))| *w > 0 && *h > 0) else {
        return Err(FileMissing::NotShown);
    };
    let pixels = u64::from(width) * u64::from(height);
    if width.max(height) > PICTURE_SIDE_MAX || pixels > PICTURE_PIXELS_MAX {
        return Err(FileMissing::TooLarge);
    }
    Ok(Picture {
        media_type: Text::new(kind).map_err(|_| FileMissing::NotShown)?,
        size_bytes: Uint64(bytes.len() as u64),
        width,
        height,
    })
}

fn at<const N: usize>(bytes: &[u8], from: usize) -> Option<[u8; N]> {
    bytes.get(from..from.checked_add(N)?)?.try_into().ok()
}

fn small(bytes: &[u8], from: usize) -> Option<u32> {
    at(bytes, from).map(|two| u16::from_le_bytes(two).into())
}

/// The header chunk is always the first one.
fn png(bytes: &[u8]) -> Option<(u32, u32)> {
    const START: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR";
    bytes.starts_with(START).then_some(())?;
    let side = |from| at(bytes, from).map(u32::from_be_bytes);
    Some((side(16)?, side(20)?))
}

/// Goes from segment to segment to the first frame header. What a segment holds, as a small picture in the data of the
/// camera, is passed over by its length.
fn jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    bytes.starts_with(&[0xff, 0xd8, 0xff]).then_some(())?;
    let mut from = 2;
    loop {
        (*bytes.get(from)? == 0xff).then_some(())?;
        // Any number of these may stand before a marker.
        while *bytes.get(from)? == 0xff {
            from += 1;
        }
        let marker = bytes[from];
        from += 1;
        match marker {
            0xc4 | 0xc8 | 0xcc => {}
            0xc0..=0xcf => {
                let side = |from| at(bytes, from).map(|two| u16::from_be_bytes(two).into());
                return Some((side(from + 5)?, side(from + 3)?));
            }
            // These have no length.
            0x01 | 0xd0..=0xd7 => continue,
            // The picture begins, or ends, without a frame.
            0x00 | 0xd8..=0xda => return None,
            _ => {}
        }
        let length = u16::from_be_bytes(at(bytes, from)?);
        (length >= 2).then_some(())?;
        from += usize::from(length);
    }
}

/// The size of the screen, which each frame has to fit: some programs draw a larger screen for a larger frame.
fn gif(bytes: &[u8]) -> Option<(u32, u32)> {
    (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")).then_some(())?;
    let screen = (small(bytes, 6)?, small(bytes, 8)?);
    let table = |packed: u8| match packed & 0x80 {
        0 => 0,
        _ => 3 << ((packed & 7) + 1),
    };
    let mut from = 13 + table(*bytes.get(10)?);
    let mut frames = 0;
    // One that ends before its end is drawn as far as it goes.
    while let Some(kind) = bytes.get(from) {
        from += match kind {
            0x21 => 2,
            0x2c => {
                let fits = |place, side, most| {
                    Some(small(bytes, from + place)? + small(bytes, from + side)? <= most)
                };
                if !fits(1, 5, screen.0)? || !fits(3, 7, screen.1)? {
                    return None;
                }
                frames += 1;
                11 + table(*bytes.get(from + 9)?)
            }
            _ => break,
        };
        while let Some(length) = bytes.get(from) {
            from += 1 + usize::from(*length);
            if *length == 0 {
                break;
            }
        }
    }
    (frames > 0).then_some(screen)
}

/// The first chunk says how large it is, in one of three ways.
fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    (bytes.starts_with(b"RIFF") && bytes.get(8..12)? == b"WEBP").then_some(())?;
    let kind: [u8; 4] = at(bytes, 12)?;
    match &kind {
        b"VP8X" => {
            let side = |from| {
                let [a, b, c] = at(bytes, from)?;
                Some(u32::from_le_bytes([a, b, c, 0]) + 1)
            };
            Some((side(24)?, side(27)?))
        }
        b"VP8L" => {
            (*bytes.get(20)? == 0x2f).then_some(())?;
            let packed = u32::from_le_bytes(at(bytes, 21)?);
            Some(((packed & 0x3fff) + 1, ((packed >> 14) & 0x3fff) + 1))
        }
        b"VP8 " => {
            (bytes.get(23..26)? == [0x9d, 0x01, 0x2a]).then_some(())?;
            Some((small(bytes, 26)? & 0x3fff, small(bytes, 28)? & 0x3fff))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_of(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend([8, 6, 0, 0, 0]);
        bytes
    }

    /// A small one stands in the data of the camera, before the real frame.
    fn jpeg_of(width: u16, height: u16) -> Vec<u8> {
        let frame = |width: u16, height: u16| {
            let mut bytes = vec![0xff, 0xc2, 0, 17, 8];
            bytes.extend(height.to_be_bytes());
            bytes.extend(width.to_be_bytes());
            bytes.extend([0; 10]);
            bytes
        };
        let mut inner = vec![0xff, 0xd8];
        inner.extend(frame(160, 120));
        let mut bytes = vec![0xff, 0xd8, 0xff, 0xe1];
        bytes.extend((inner.len() as u16 + 2).to_be_bytes());
        bytes.extend(inner);
        // A table, with a marker that is no frame, after two that only fill.
        bytes.extend([0xff, 0xff, 0xff, 0xc4, 0, 4, 1, 2]);
        bytes.extend(frame(width, height));
        bytes
    }

    fn gif_of(screen: (u16, u16), place: (u16, u16), frame: (u16, u16)) -> Vec<u8> {
        let mut bytes = b"GIF89a".to_vec();
        for side in [screen.0, screen.1] {
            bytes.extend(side.to_le_bytes());
        }
        // A table of two colours.
        bytes.extend([0x80, 0, 0, 0, 0, 0, 255, 255, 255]);
        // What stands before a frame, and the frame.
        bytes.extend([0x21, 0xf9, 4, 0, 0, 0, 0, 0, 0x2c]);
        for side in [place.0, place.1, frame.0, frame.1] {
            bytes.extend(side.to_le_bytes());
        }
        bytes.extend([0, 2, 2, 0x4c, 0x01, 0, 0x3b]);
        bytes
    }

    fn webp_of(kind: &[u8; 4], rest: &[u8]) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WEBP".to_vec();
        bytes.extend(kind);
        bytes.extend([0; 4]);
        bytes.extend(rest);
        bytes
    }

    fn said(bytes: &[u8]) -> Result<(String, u32, u32), FileMissing> {
        read(bytes).map(|p| (p.media_type.as_str().to_owned(), p.width, p.height))
    }

    #[test]
    fn each_kind_says_its_size() {
        let ok = |kind: &str, w, h| Ok((kind.to_owned(), w, h));
        assert_eq!(said(&png_of(1280, 720)), ok("image/png", 1280, 720));
        assert_eq!(said(&jpeg_of(4032, 3024)), ok("image/jpeg", 4032, 3024));
        let gif = gif_of((320, 200), (20, 0), (300, 200));
        assert_eq!(said(&gif), ok("image/gif", 320, 200));
        let extended = [0, 0, 0, 0, 0x7f, 0x02, 0, 0xdf, 0x01, 0];
        let webp = webp_of(b"VP8X", &extended);
        assert_eq!(said(&webp), ok("image/webp", 640, 480));
        let packed: u32 = (640 - 1) | ((480 - 1) << 14);
        let lossless = [&[0x2f][..], &packed.to_le_bytes()].concat();
        let webp = webp_of(b"VP8L", &lossless);
        assert_eq!(said(&webp), ok("image/webp", 640, 480));
        let lossy = [0, 0, 0, 0x9d, 0x01, 0x2a, 0x80, 0x02, 0xe0, 0x01];
        let webp = webp_of(b"VP8 ", &lossy);
        assert_eq!(said(&webp), ok("image/webp", 640, 480));
    }

    #[test]
    fn what_is_no_picture_of_the_list_is_not_shown() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script/></svg>"#;
        for bytes in [
            &b""[..],
            b"hello",
            b"<!doctype html><img>",
            svg,
            b"%PDF-1.7",
            b"BM\0\0\0\0\0\0",
            b"II*\0",
            &png_of(0, 10),
            &gif_of((10, 10), (0, 0), (0, 0))[..13],
            // A frame that leaves the screen.
            &gif_of((10, 10), (0, 0), (4000, 4000)),
            &gif_of((10, 10), (9, 0), (2, 2)),
        ] {
            assert_eq!(read(bytes), Err(FileMissing::NotShown), "{bytes:?}");
        }
    }

    /// Nothing before the end of any of them makes it panic, and none is taken for another kind.
    #[test]
    fn a_piece_of_a_picture_says_the_same_or_nothing() {
        let packed = [0x2f, 0x7f, 0xc2, 0x77, 0];
        for whole in [
            png_of(3, 2),
            jpeg_of(3, 2),
            gif_of((3, 2), (0, 0), (3, 2)),
            webp_of(b"VP8L", &packed),
        ] {
            let all = read(&whole).expect("a picture");
            for end in 0..whole.len() {
                if let Ok(part) = read(&whole[..end]) {
                    let size = (all.width, all.height);
                    assert_eq!((part.width, part.height), size, "{end}");
                    assert_eq!(part.media_type, all.media_type);
                }
            }
        }
    }

    #[test]
    fn a_picture_that_takes_too_much_is_too_large() {
        assert!(read(&png_of(8000, 5000)).is_ok());
        assert!(read(&png_of(16_384, 2_000)).is_ok());
        for (width, height) in [(8001, 5000), (16_385, 1), (1, 16_385), (u32::MAX, u32::MAX)] {
            let read = read(&png_of(width, height));
            assert_eq!(read, Err(FileMissing::TooLarge), "{width} {height}");
        }
        let mut heavy = png_of(10, 10);
        heavy.resize(FILE_BYTES_MAX, 0);
        assert!(read(&heavy).is_ok());
        heavy.push(0);
        assert_eq!(read(&heavy), Err(FileMissing::TooLarge));
    }
}
