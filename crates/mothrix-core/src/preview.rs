// SPDX-License-Identifier: MPL-2.0

//! Turn downloaded images into small [`Preview`]s for the conversation view.

use image::{GenericImageView, imageops::FilterType};

use crate::model::Preview;

/// Largest preview, in terminal cells. Two pixels fit into one cell
/// vertically, so this is 48 x 28 pixels.
pub const MAX_COLS: u32 = 48;
pub const MAX_ROWS: u32 = 14;

/// Box for the sharper version shown through the kitty graphics protocol.
const HD_MAX_COLS: u32 = 60;
const HD_MAX_ROWS: u32 = 18;
/// How far a small picture may be enlarged.
const HD_MAX_UPSCALE: f64 = 3.0;
/// Pixels sent per cell column (terminal cells are roughly 10 px wide).
const HD_CELL_WIDTH_PX: u32 = 12;

/// The longest side of a picture that is decoded for showing, in pixels,
/// and the memory decoding one may take.
const MAX_SIDE: u32 = 10_000;
/// A 24-megapixel photo is 73 MB decoded; turned upright, twice that
/// for a moment.
const MAX_DECODED: u64 = 128 * 1024 * 1024;

/// Pictures decoded at once, in all accounts and rooms together: each
/// may take [`MAX_DECODED`] (twice, turned upright), and anyone in a
/// room can post pictures that do.
const DECODING_AT_ONCE: usize = 2;

static DECODING: Gate = Gate {
    busy: std::sync::Mutex::new(0),
    free: std::sync::Condvar::new(),
};

/// A count of what may run at once, for the threads that decode (they
/// may wait: they are the blocking pool's).
struct Gate {
    busy: std::sync::Mutex<usize>,
    free: std::sync::Condvar,
}

impl Gate {
    fn run<T>(&'static self, work: impl FnOnce() -> T) -> T {
        struct Done(&'static Gate);
        impl Drop for Done {
            fn drop(&mut self) {
                let mut busy = self.0.busy.lock().unwrap_or_else(|e| e.into_inner());
                *busy -= 1;
                self.0.free.notify_one();
            }
        }
        let mut busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        while *busy >= DECODING_AT_ONCE {
            busy = self.free.wait(busy).unwrap_or_else(|e| e.into_inner());
        }
        *busy += 1;
        drop(busy);
        let _done = Done(self);
        work()
    }
}

/// What reads the picture in `bytes`, unless decoding it would take more
/// memory than a large photo needs. A few kilobytes can claim to be a
/// picture of any size, and decoding takes the memory it claims.
fn decoder_of(bytes: &[u8]) -> Option<impl image::ImageDecoder + '_> {
    use image::ImageDecoder;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODED);
    reader.limits(limits);
    let decoder = reader.into_decoder().ok()?;
    // The limits above hold for what the decoder itself needs. The
    // picture it is decoded into is ours to check: the longest sides
    // allowed, at eight bytes a pixel, would be 800 MB.
    (decoder.total_bytes() <= MAX_DECODED).then_some(decoder)
}

/// Decode `bytes`, turned as the camera said it was held (EXIF
/// orientation: phones store a photo as the sensor saw it and say how to
/// turn it).
fn decode_upright(bytes: &[u8]) -> Option<image::DynamicImage> {
    use image::ImageDecoder;
    let mut decoder = decoder_of(bytes)?;
    let orientation = decoder.orientation().ok();
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        picture.apply_orientation(orientation);
    }
    Some(picture)
}

/// Decode `bytes` and scale the picture down to at most [`MAX_COLS`] x
/// [`MAX_ROWS`] cells, keeping its aspect ratio. Small pictures are not
/// blown up. Returns `None` for anything the decoder rejects.
pub fn make_preview(bytes: &[u8]) -> Option<Preview> {
    DECODING.run(|| preview_of(bytes))
}

fn preview_of(bytes: &[u8]) -> Option<Preview> {
    let picture = decode_upright(bytes)?;
    let (width, height) = picture.dimensions();
    if width == 0 || height == 0 {
        return None;
    }

    // Terminal cells are about twice as tall as wide, and a cell holds two
    // stacked pixels, so preview pixels are roughly square.
    let scale = (MAX_COLS as f64 / width as f64)
        .min((MAX_ROWS * 2) as f64 / height as f64)
        .min(1.0);
    let target_width = ((width as f64 * scale).round() as u32).max(1);
    let mut target_height = ((height as f64 * scale).round() as u32).max(2);
    target_height += target_height % 2;

    let scaled = picture
        .resize_exact(target_width, target_height, FilterType::Triangle)
        .to_rgba8();

    // The sharper version for terminals with real graphics: a box of cells
    // with the picture's shape (a cell is about twice as tall as wide), and
    // a PNG with enough pixels to fill it crisply.
    let box_scale =
        (HD_MAX_COLS as f64 / width as f64).min((HD_MAX_ROWS * 2) as f64 / height as f64);
    // Tiny pictures may grow, but not into a blur.
    let box_scale = box_scale.min(HD_MAX_UPSCALE);
    let png_columns = ((width as f64 * box_scale).round() as u32).clamp(2, HD_MAX_COLS);
    let png_rows = ((height as f64 * box_scale / 2.0).round() as u32).clamp(1, HD_MAX_ROWS);
    let detail = picture.resize(
        (png_columns * HD_CELL_WIDTH_PX).min(width.max(png_columns * 4)),
        (png_rows * HD_CELL_WIDTH_PX * 2).min(height.max(png_rows * 8)),
        FilterType::Triangle,
    );
    let mut png = Vec::new();
    if detail
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .is_err()
    {
        png.clear();
    }

    Some(Preview {
        width: target_width as usize,
        height: target_height as usize,
        pixels: scaled.pixels().map(|pixel| pixel.0).collect(),
        png,
        png_columns: png_columns as usize,
        png_rows: png_rows as usize,
    })
}

/// The side of an avatar, in pixels: sharp at 52 points on a 3x screen.
pub const AVATAR_SIDE: u32 = 160;

/// A room's or person's picture as a square PNG of [`AVATAR_SIDE`],
/// cut to fill it (an avatar is drawn in a circle).
pub fn make_avatar(bytes: &[u8]) -> Option<Vec<u8>> {
    DECODING.run(|| avatar_of(bytes))
}

fn avatar_of(bytes: &[u8]) -> Option<Vec<u8>> {
    let picture = decode_upright(bytes)?;
    let (width, height) = picture.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let side = AVATAR_SIDE.min(width.min(height));
    let square = picture.resize_to_fill(side, side, FilterType::Triangle);
    let mut png = Vec::new();
    square
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_avatar_is_a_square_cut_from_the_middle() {
        let made = make_avatar(&png(400, 200)).expect("an avatar");
        let avatar = image::load_from_memory(&made).expect("a PNG");
        assert_eq!(avatar.dimensions(), (AVATAR_SIDE, AVATAR_SIDE));
        // Red on the left half, blue on the right: the middle keeps both.
        assert_eq!(avatar.get_pixel(2, 80).0, [255, 0, 0, 255]);
        assert_eq!(avatar.get_pixel(AVATAR_SIDE - 3, 80).0, [0, 0, 255, 255]);
        // A small one is not blown up.
        let small = image::load_from_memory(&make_avatar(&png(40, 60)).unwrap()).unwrap();
        assert_eq!(small.dimensions(), (40, 40));
        assert!(make_avatar(b"not a picture").is_none());
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut picture = image::RgbaImage::new(width, height);
        for (x, _, pixel) in picture.enumerate_pixels_mut() {
            *pixel = if x < width / 2 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            };
        }
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(picture)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("encodable");
        bytes
    }

    #[test]
    fn large_pictures_are_scaled_into_the_box_keeping_their_shape() {
        let preview = make_preview(&png(960, 480)).expect("decodes");
        assert_eq!((preview.width, preview.height), (48, 24));
        assert_eq!(preview.rows(), 12);
        assert_eq!(preview.pixels.len(), 48 * 24);
        assert_eq!(preview.pixel(2, 5), [255, 0, 0, 255]);
        assert_eq!(preview.pixel(45, 5), [0, 0, 255, 255]);

        // The sharper version fills a 60 x 15 cell box with a real PNG.
        assert_eq!((preview.png_columns, preview.png_rows), (60, 15));
        let detail = image::load_from_memory(&preview.png).expect("valid png");
        assert_eq!(detail.dimensions(), (720, 360));

        let tall = make_preview(&png(100, 1000)).expect("decodes");
        assert_eq!(tall.height, 28);
        assert!(tall.width <= 4);
    }

    #[test]
    fn small_pictures_keep_their_size_with_an_even_height() {
        let preview = make_preview(&png(10, 5)).expect("decodes");
        assert_eq!((preview.width, preview.height), (10, 6));
        // Enlarged at most three times, and never beyond its own pixels.
        assert_eq!((preview.png_columns, preview.png_rows), (30, 8));
        let detail = image::load_from_memory(&preview.png).expect("valid png");
        assert!(
            detail.width() >= 10 && detail.width() <= 120,
            "{}",
            detail.width()
        );
    }

    /// A JPEG, left half red and right half blue, whose EXIF says it is
    /// upside down (orientation 3).
    fn jpeg_upside_down(width: u32, height: u32) -> Vec<u8> {
        let picture = image::load_from_memory(&png(width, height))
            .unwrap()
            .to_rgb8();
        let mut plain = Vec::new();
        image::DynamicImage::ImageRgb8(picture)
            .write_to(
                &mut std::io::Cursor::new(&mut plain),
                image::ImageFormat::Jpeg,
            )
            .expect("encodable");
        // An APP1 segment: "Exif", a little-endian TIFF header and one IFD
        // entry, Orientation (0x0112), SHORT, 1, value 3.
        let mut tiff = b"II*\0\x08\0\0\0".to_vec();
        tiff.extend([1, 0]);
        tiff.extend([0x12, 0x01, 3, 0, 1, 0, 0, 0, 3, 0, 0, 0]);
        tiff.extend([0, 0, 0, 0]);
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend(tiff);
        let length = (app1.len() + 2) as u16;
        let mut bytes = plain[..2].to_vec();
        bytes.extend([0xFF, 0xE1]);
        bytes.extend(length.to_be_bytes());
        bytes.extend(app1);
        bytes.extend(&plain[2..]);
        bytes
    }

    #[test]
    fn a_photo_is_turned_as_its_exif_says() {
        let preview = make_preview(&jpeg_upside_down(40, 20)).expect("decodes");
        // Turned half round: blue now on the left, red on the right.
        let [r, _, b, _] = preview.pixel(2, 5);
        assert!(b > 200 && r < 60, "left is {r},{b}");
        let [r, _, b, _] = preview.pixel(37, 5);
        assert!(r > 200 && b < 60, "right is {r},{b}");
    }

    /// The beginning of a PNG that says it holds `side` x `side` pixels
    /// of four 16-bit channels: all a decoder reads before it is asked
    /// for the picture.
    fn png_claiming(side: u32) -> Vec<u8> {
        fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
            let named: Vec<u8> = kind.iter().chain(data).copied().collect();
            let mut crc = u32::MAX;
            for byte in &named {
                crc ^= u32::from(*byte);
                for _ in 0..8 {
                    crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
                }
            }
            let mut out = (data.len() as u32).to_be_bytes().to_vec();
            out.extend(named);
            out.extend((!crc).to_be_bytes());
            out
        }
        let mut header = Vec::new();
        header.extend(side.to_be_bytes());
        header.extend(side.to_be_bytes());
        // 16 bits, red green blue alpha; no interlacing.
        header.extend([16, 6, 0, 0, 0]);
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend(chunk(b"IHDR", &header));
        bytes.extend(chunk(b"IDAT", &[0x78, 0x9c]));
        bytes
    }

    #[test]
    fn only_so_many_pictures_are_decoded_at_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NOW: AtomicUsize = AtomicUsize::new(0);
        static MOST: AtomicUsize = AtomicUsize::new(0);
        let threads: Vec<_> = (0..8)
            .map(|_| {
                std::thread::spawn(|| {
                    DECODING.run(|| {
                        let now = NOW.fetch_add(1, Ordering::SeqCst) + 1;
                        MOST.fetch_max(now, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        NOW.fetch_sub(1, Ordering::SeqCst);
                    })
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        assert!(MOST.load(Ordering::SeqCst) <= DECODING_AT_ONCE);
        assert!(MOST.load(Ordering::SeqCst) >= 1);
    }

    #[test]
    fn a_picture_that_would_decode_into_too_much_memory_is_not_decoded() {
        // 10000 x 10000 at eight bytes a pixel: 800 MB out of a file
        // that is small when its pixels are all alike.
        assert!(decoder_of(&png_claiming(MAX_SIDE)).is_none());
        assert!(make_preview(&png_claiming(MAX_SIDE)).is_none());
        // The same kind of picture in a size a camera makes is read.
        assert!(decoder_of(&png_claiming(4000)).is_some());
    }

    #[test]
    fn garbage_is_rejected() {
        assert!(make_preview(b"not an image").is_none());
    }
}
