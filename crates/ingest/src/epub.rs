//! Reads an EPUB container safely and writes it back with changed documents.

use crate::IngestError;
use quick_xml::{Reader, events::Event};
use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read, Write};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const MAX_ENTRIES: usize = 20_000;
const MAX_ENTRY_BYTES: u64 = 256 << 20;
const MAX_TOTAL_BYTES: u64 = 1 << 30;
/// Real books rarely pass 20:1 overall; zip bombs start around 1000:1.
const MAX_RATIO: u64 = 200;

pub struct Epub {
    bytes: Vec<u8>,
    pub opf_path: String,
    pub opf: String,
    /// The EPUB 3 contents page.
    pub nav: Option<(String, Vec<u8>)>,
    /// The EPUB 2 contents file.
    pub ncx: Option<(String, String)>,
    /// Content documents in reading order, each listed once.
    pub documents: Vec<Document>,
}

pub struct Document {
    pub path: String,
    /// `None` when the book lists a page it does not contain.
    pub bytes: Option<Vec<u8>>,
}

impl Epub {
    pub fn open(bytes: Vec<u8>) -> Result<Self, IngestError> {
        let mut zip = ZipArchive::new(Cursor::new(bytes.as_slice()))?;
        check_limits(&mut zip, bytes.len() as u64)?;
        if let Some(enc) = read_text(&mut zip, "META-INF/encryption.xml")? {
            // Obfuscated fonts also use this file and are harmless.
            let font_only = attributes(&enc, "EncryptionMethod", &["Algorithm"])?
                .iter()
                .all(|a| a[0].contains("idpf.org/2008/embedding") || a[0].contains("adobe.com/pdf/enc#RC"));
            if !font_only {
                return Err(IngestError::Drm);
            }
        }
        let invalid = |m: &str| IngestError::InvalidEpub(m.into());
        let container = read_text(&mut zip, "META-INF/container.xml")?.ok_or_else(|| invalid("no container.xml"))?;
        let opf_path = attributes(&container, "rootfile", &["full-path"])?
            .into_iter()
            .next()
            .map(|a| a[0].clone())
            .ok_or_else(|| invalid("no package document"))?;
        let opf = read_text(&mut zip, &opf_path)?.ok_or_else(|| invalid("package document is missing"))?;
        let mut manifest: HashMap<String, (String, String)> = HashMap::new();
        let (mut nav, mut ncx) = (None, None);
        for a in attributes(&opf, "item", &["id", "href", "media-type", "properties"])? {
            let path = resolve(&opf_path, &a[1]);
            if a[3].split_whitespace().any(|p| p == "nav") {
                nav = read_bytes(&mut zip, &path)?.map(|b| (path.clone(), b));
            }
            if a[2] == "application/x-dtbncx+xml" {
                // An unreadable NCX only costs translated contents labels.
                ncx = read_text(&mut zip, &path).ok().flatten().map(|t| (path.clone(), t));
            }
            manifest.insert(a[0].clone(), (path, a[2].clone()));
        }
        let mut documents: Vec<Document> = Vec::new();
        for idref in attributes(&opf, "itemref", &["idref"])? {
            let Some((path, media)) = manifest.get(&idref[0]) else { continue };
            let is_page = matches!(media.as_str(), "application/xhtml+xml" | "text/html" | "text/x-oeb1-document");
            if is_page && !documents.iter().any(|d| d.path == *path) {
                documents.push(Document { path: path.clone(), bytes: read_bytes(&mut zip, path)? });
            }
        }
        drop(zip);
        Ok(Self { bytes, opf_path, opf, nav, ncx, documents })
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn read(&self, path: &str) -> Result<Option<Vec<u8>>, IngestError> {
        read_bytes(&mut ZipArchive::new(Cursor::new(self.bytes.as_slice()))?, path)
    }

    pub fn has(&self, path: &str) -> Result<bool, IngestError> {
        Ok(ZipArchive::new(Cursor::new(self.bytes.as_slice()))?.index_for_name(path).is_some())
    }

    /// Writes a copy with some files replaced and some taken from another book
    /// under a new name. Everything else is copied raw.
    pub fn join(
        &self,
        changed: &BTreeMap<String, String>,
        other: &Epub,
        files: &[(String, String)],
    ) -> Result<Vec<u8>, IngestError> {
        let first = self.write(changed, &BTreeMap::new())?;
        let mut out = ZipWriter::new_append(Cursor::new(first))?;
        let mut zip = ZipArchive::new(Cursor::new(other.bytes.as_slice()))?;
        for (from, to) in files {
            let Some(i) = zip.index_for_name(from) else { continue };
            out.raw_copy_file_rename(zip.by_index_raw(i)?, to)?;
        }
        Ok(out.finish()?.into_inner())
    }

    /// Writes a copy with some files replaced or added. Other entries are copied
    /// raw, so their compressed bytes are identical.
    pub fn write(
        &self,
        changed: &BTreeMap<String, String>,
        added: &BTreeMap<String, String>,
    ) -> Result<Vec<u8>, IngestError> {
        let mut zip = ZipArchive::new(Cursor::new(self.bytes.as_slice()))?;
        let mut out = ZipWriter::new(Cursor::new(Vec::with_capacity(self.bytes.len())));
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        out.start_file("mimetype", stored)?;
        out.write_all(b"application/epub+zip")?;
        for i in 0..zip.len() {
            let file = zip.by_index_raw(i)?;
            let name = file.name()?.into_owned();
            if name == "mimetype" || added.contains_key(&name) {
                continue;
            }
            match changed.get(&name) {
                Some(text) => {
                    drop(file);
                    out.start_file(&name, SimpleFileOptions::default())?;
                    out.write_all(text.as_bytes())?;
                }
                None => out.raw_copy_file(file)?,
            }
        }
        for (name, text) in added {
            out.start_file(name, SimpleFileOptions::default())?;
            out.write_all(text.as_bytes())?;
        }
        Ok(out.finish()?.into_inner())
    }
}

type Zip<'a> = ZipArchive<Cursor<&'a [u8]>>;

fn check_limits(zip: &mut Zip, compressed: u64) -> Result<(), IngestError> {
    let bad = |m: String| Err(IngestError::UnsafeArchive(m));
    if zip.len() > MAX_ENTRIES {
        return bad(format!("{} entries", zip.len()));
    }
    let mut total = 0u64;
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i)?;
        if f.enclosed_name().is_none() {
            return bad(format!("path {:?}", f.name().ok()));
        }
        total = total.saturating_add(f.size());
        if f.size() > MAX_ENTRY_BYTES || total > MAX_TOTAL_BYTES {
            return bad("too large when unpacked".into());
        }
    }
    if total / compressed.max(1) > MAX_RATIO {
        return bad("suspicious compression ratio".into());
    }
    Ok(())
}

fn read_bytes(zip: &mut Zip, path: &str) -> Result<Option<Vec<u8>>, IngestError> {
    let file = match zip.by_name(path) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    // The declared size can lie, so the limit also applies while reading.
    let mut out = Vec::new();
    file.take(MAX_ENTRY_BYTES + 1).read_to_end(&mut out)?;
    if out.len() as u64 > MAX_ENTRY_BYTES {
        return Err(IngestError::UnsafeArchive("entry larger than declared".into()));
    }
    Ok(Some(out))
}

fn read_text(zip: &mut Zip, path: &str) -> Result<Option<String>, IngestError> {
    read_bytes(zip, path)?.map(|b| String::from_utf8(b).map_err(|_| IngestError::Encoding)).transpose()
}

/// Attribute values of every element with this local name; missing ones are empty.
pub(crate) fn attributes(xml: &str, element: &str, names: &[&str]) -> Result<Vec<Vec<String>>, IngestError> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    loop {
        let at = reader.buffer_position() as usize;
        match reader.read_event().map_err(|e| IngestError::Malformed { at, message: e.to_string() })? {
            Event::Eof => return Ok(out),
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == element => {
                let get = |n: &&str| {
                    let raw = e.try_get_attribute(n).ok().flatten().map(|a| a.value.to_string()).unwrap_or_default();
                    quick_xml::escape::unescape(&raw).map(|v| v.into_owned()).unwrap_or(raw)
                };
                out.push(names.iter().map(get).collect());
            }
            _ => {}
        }
    }
}

/// Several files from a book that was checked when it was imported.
pub fn read_files(book: &[u8], paths: &[&str]) -> Result<Vec<Option<Vec<u8>>>, IngestError> {
    let mut zip = ZipArchive::new(Cursor::new(book))?;
    paths.iter().map(|p| read_bytes(&mut zip, p)).collect()
}

/// Resolves a link against the folder of the file it is in.
pub(crate) fn resolve(opf_path: &str, href: &str) -> String {
    let href = percent_decode(href.split('#').next().unwrap_or(href));
    let mut parts: Vec<&str> = opf_path.split('/').collect();
    parts.pop();
    for p in href.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten();
        match hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}
