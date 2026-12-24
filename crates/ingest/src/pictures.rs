//! Where a book's pictures belong, for reading it without exporting. Nothing is
//! stored: it is worked out from the book file, so older imports have pictures too.

use crate::{
    IngestError,
    epub::{Document, Epub, attributes, resolve},
    repair::decode_markup,
    xhtml::tag_spans,
};
use std::collections::{BTreeMap, BTreeSet};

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
    Ok(epub.documents.iter().filter_map(|d| Some((d.path.clone(), on_page(&epub, repaired, d)?))).collect())
}

/// `None` for the contents page, and for a page that is not in the book.
fn on_page(epub: &Epub, repaired: &BTreeMap<String, String>, d: &Document) -> Option<Vec<Picture>> {
    if epub.nav.as_ref().is_some_and(|(p, _)| *p == d.path) {
        return None;
    }
    let text = match (repaired.get(&d.path), &d.bytes) {
        (Some(t), _) => t.clone(),
        (None, Some(b)) => decode_markup(b.clone()).map(|t| t.0).unwrap_or_default(),
        (None, None) => return None,
    };
    Some(find(&d.path, &text))
}

/// Offers the pictures that could be the cover until `take` accepts one: first those
/// the book names as its cover (`true`), then all others in reading order.
pub fn cover<T>(
    container: Vec<u8>,
    repaired: &BTreeMap<String, String>,
    mut take: impl FnMut(&[u8], bool) -> Option<T>,
) -> Result<Option<T>, IngestError> {
    let epub = Epub::open(container)?;
    let Some(named) = named_covers(&epub)? else { return Ok(None) };
    let named = named.into_iter().map(|f| (f, true));
    let others = epub.documents.iter().filter_map(|d| on_page(&epub, repaired, d)).flatten().map(|p| (p.file, false));
    let mut seen = BTreeSet::new();
    for (file, named) in named.chain(others) {
        if !seen.insert(file.clone()) {
            continue;
        }
        // One unreadable picture says nothing about the next.
        if let Some(found) = epub.read(&file).ok().flatten().and_then(|b| take(&b, named)) {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// What the package calls the cover: a picture, or a page with one. `None` if the
/// cover is a drawing, which cannot be shown.
fn named_covers(epub: &Epub) -> Result<Option<Vec<String>>, IngestError> {
    let items = attributes(&epub.opf, "item", &["id", "href", "media-type", "properties"])?;
    let metas = attributes(&epub.opf, "meta", &["name", "content"])?;
    let old = metas.iter().find(|m| m[0] == "cover").map(|m| m[1].as_str());
    let marked = items.iter().filter(|i| i[3].split_whitespace().any(|p| p == "cover-image"));
    // Some books give the file here instead of its ID.
    let by_id = items.iter().filter(|i| old.is_some_and(|c| !c.is_empty() && (i[0] == c || i[1] == c)));
    let mut out = Vec::new();
    let mut pages = Vec::new();
    for i in marked.chain(by_id) {
        let path = resolve(&epub.opf_path, &i[1]);
        match i[2].as_str() {
            "image/svg+xml" => return Ok(None),
            "application/xhtml+xml" | "text/html" => pages.push(path),
            _ => out.push(path),
        }
    }
    let guide = attributes(&epub.opf, "reference", &["type", "href"])?;
    pages.extend(guide.iter().filter(|r| r[0] == "cover").map(|r| resolve(&epub.opf_path, &r[1])));
    for page in pages {
        let text = epub.read(&page).ok().flatten().and_then(|b| decode_markup(b).ok());
        out.extend(text.and_then(|t| find(&page, &t.0).into_iter().next()).map(|p| p.file));
    }
    Ok(Some(out))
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
