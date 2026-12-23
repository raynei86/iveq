//! Where a book's pictures belong, for reading it without exporting. Nothing is
//! stored: it is worked out from the book file, so older imports have pictures too.

use crate::{
    IngestError,
    epub::{Epub, resolve},
    repair::decode_markup,
    xhtml::tag_spans,
};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// Byte offset in the page, on the same scale as paragraph spans.
    pub at: usize,
    /// Path inside the book file.
    pub file: String,
}

/// Every page in reading order with its pictures.
pub fn pages(
    container: Vec<u8>,
    repaired: &BTreeMap<String, String>,
) -> Result<Vec<(String, Vec<Picture>)>, IngestError> {
    let epub = Epub::open(container)?;
    let nav = epub.nav.as_ref().map(|(p, _)| p.as_str());
    let mut out = Vec::new();
    for d in &epub.documents {
        if Some(d.path.as_str()) == nav {
            continue;
        }
        let text = match (repaired.get(&d.path), &d.bytes) {
            (Some(t), _) => t.clone(),
            (None, Some(b)) => decode_markup(b.clone()).map(|t| t.0).unwrap_or_default(),
            (None, None) => continue,
        };
        out.push((d.path.clone(), find(&d.path, &text)));
    }
    Ok(out)
}

fn find(page: &str, text: &str) -> Vec<Picture> {
    // Most pages have none, and looking is much cheaper than parsing.
    let lower = text.to_ascii_lowercase();
    if !lower.contains("<img") && !lower.contains("image") {
        return Vec::new();
    }
    let mut out = Vec::new();
    for t in tag_spans(text) {
        let names: &[&str] = match t.name.as_str() {
            "img" => &["src"],
            // Full-page art is often an SVG around one picture.
            "image" => &["xlink:href", "href"],
            _ => continue,
        };
        let Some(link) = names.iter().find_map(|n| t.attribute(text, n)) else { continue };
        let raw = &text[link.value];
        let link = quick_xml::escape::unescape(raw).map(|v| v.into_owned()).unwrap_or_else(|_| raw.into());
        // Only files inside the book, never the internet or embedded data.
        if !link.contains(':') {
            out.push(Picture { at: t.open.start, file: resolve(page, &link) });
        }
    }
    out
}

/// Width, height and media type; `None` for anything a reader could not show.
pub fn measure(bytes: &[u8]) -> Option<(u32, u32, &'static str)> {
    use imagesize::ImageType;
    let media = match imagesize::image_type(bytes).ok()? {
        ImageType::Jpeg => "image/jpeg",
        ImageType::Png => "image/png",
        ImageType::Gif => "image/gif",
        ImageType::Webp => "image/webp",
        _ => return None,
    };
    let s = imagesize::blob_size(bytes).ok()?;
    Some((s.width.try_into().ok()?, s.height.try_into().ok()?, media))
}
