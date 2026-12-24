//! Small covers for the shelf. Each is made once and kept beside its book as
//! `ID.cover`; an empty file says that the book has none.

use crate::{
    App, Fail,
    books::{blocking, write_whole},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{ImageReader, Limits, Rgb, RgbImage, codecs::jpeg::JpegEncoder};
use iveq_ingest::pictures;
use iveq_store::{Store, repo};
use iveq_types::ErrorCode;
use std::{
    io::Cursor,
    panic::catch_unwind,
    path::{Path, PathBuf},
};

/// Twice what a card shows, so it stays sharp on dense screens.
const SIZE: (u32, u32) = (360, 540);
/// The shorter side of a picture that can stand in for a cover. Leaves out
/// ornaments, banners and characters drawn as pictures.
const LARGE: u32 = 200;
/// Scans of covers have up to 20 million. More would take too much memory.
const MOST_PIXELS: u64 = 40_000_000;
/// Broken pictures to try before giving up.
const TRIES: u32 = 5;

pub(crate) fn kept_at(book: &Path) -> PathBuf {
    book.with_extension("cover")
}

/// The picture as a small JPEG; `None` if it cannot be read.
fn shrink(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let mut picture = reader.decode().ok()?;
    if picture.width() > SIZE.0 || picture.height() > SIZE.1 {
        picture = picture.thumbnail(SIZE.0, SIZE.1);
    }
    let picture = picture.into_rgba8();
    // JPEG has no transparency, so that becomes white.
    let flat = RgbImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [r, g, b, a] = picture.get_pixel(x, y).0.map(u32::from);
        Rgb([r, g, b].map(|c| ((c * a + 255 * (255 - a)) / 255) as u8))
    });
    let mut out = Vec::new();
    flat.write_with_encoder(JpegEncoder::new_with_quality(&mut out, 82)).ok()?;
    Some(out)
}

fn make(store: &Store) -> Result<Option<Vec<u8>>, Fail> {
    let (container, repaired) = store.read(repo::source_files)?;
    let mut tries = 0;
    let found = pictures::cover(container, &repaired, |bytes, named| {
        let (width, height, _) = pictures::measure(bytes)?;
        let fits = u64::from(width) * u64::from(height) <= MOST_PIXELS;
        if !fits || !(named || width.min(height) >= LARGE) || tries == TRIES {
            return None;
        }
        tries += 1;
        // A decoder that trips over a strange file must not take the shelf with it.
        catch_unwind(|| shrink(bytes)).ok().flatten()
    });
    // A book that cannot be searched has no cover, now or later.
    Ok(found.ok().flatten())
}

impl App {
    pub(crate) async fn cover_get(&self, id: String) -> Result<Option<String>, Fail> {
        let _one = self.s.covers.lock().await;
        let shelved = self.s.library.books()?.into_iter().find(|b| b.id == id);
        let shelved = shelved.ok_or_else(|| Fail::new(ErrorCode::NotFound, "This book is no longer on the shelf."))?;
        let path = self.book_path(&shelved.file);
        let open = [self.current().ok(), self.running()].into_iter().flatten().find(|o| o.id == id);
        blocking(move || {
            let cover = match std::fs::read(kept_at(&path)) {
                Ok(b) if b.is_empty() || pictures::measure(&b).is_some() => b,
                _ => {
                    // Opening would make a new, empty file.
                    if !path.exists() {
                        return Err(Fail::new(ErrorCode::NotFound, "This book's file is missing."));
                    }
                    let made = match &open {
                        Some(o) => make(&o.store),
                        None => make(&Store::open(&path)?),
                    };
                    let made = made?.unwrap_or_default();
                    // If it cannot be kept, it is made again next time.
                    let _ = write_whole(&kept_at(&path), &made);
                    made
                }
            };
            Ok((!cover.is_empty()).then(|| format!("data:image/jpeg;base64,{}", STANDARD.encode(cover))))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};

    fn file(p: &RgbaImage, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(vec![]);
        p.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    #[test]
    fn every_kind_of_picture_becomes_a_small_jpeg() {
        let mut p = RgbaImage::from_pixel(1200, 900, Rgba([0, 0, 0, 0]));
        for y in 0..900 {
            (600..1200).for_each(|x| p.put_pixel(x, y, Rgba([20, 120, 60, 255])));
        }
        for format in [ImageFormat::Png, ImageFormat::Gif, ImageFormat::WebP] {
            let small = image::load_from_memory(&shrink(&file(&p, format)).unwrap()).unwrap().into_rgb8();
            assert_eq!(small.dimensions(), (360, 270));
            assert!(small.get_pixel(20, 20).0.iter().all(|c| *c > 245), "nothing becomes white");
            assert!(small.get_pixel(340, 20).0[0] < 40);
        }
        let little = RgbaImage::from_pixel(100, 150, Rgba([9, 9, 9, 255]));
        let same = shrink(&file(&little, ImageFormat::Png)).unwrap();
        assert_eq!(pictures::measure(&same).unwrap(), (100, 150, "image/jpeg"), "small ones are not blown up");
    }
}
