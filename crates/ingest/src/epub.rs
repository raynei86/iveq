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
    /// Content documents in reading order: path and text.
    pub documents: Vec<Document>,
    pub vertical_or_rtl: bool,
}

pub struct Document {
    pub path: String,
    pub text: Result<String, IngestError>,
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
        let container = read_text(&mut zip, "META-INF/container.xml")?
            .ok_or_else(|| IngestError::InvalidEpub("no container.xml".into()))?;
        let opf_path = attributes(&container, "rootfile", &["full-path"])?
            .into_iter()
            .next()
            .map(|a| a[0].clone())
            .ok_or_else(|| IngestError::InvalidEpub("no package document".into()))?;
        let opf = read_text(&mut zip, &opf_path)?
            .ok_or_else(|| IngestError::InvalidEpub("package document is missing".into()))?;
        let manifest: HashMap<String, (String, String)> = attributes(&opf, "item", &["id", "href", "media-type"])?
            .into_iter()
            .map(|a| (a[0].clone(), (a[1].clone(), a[2].clone())))
            .collect();
        let vertical_or_rtl = attributes(&opf, "spine", &["page-progression-direction"])?.iter().any(|a| a[0] == "rtl");
        let mut documents = Vec::new();
        for idref in attributes(&opf, "itemref", &["idref"])? {
            let Some((href, media)) = manifest.get(&idref[0]) else { continue };
            if media != "application/xhtml+xml" {
                continue;
            }
            let path = resolve(&opf_path, href);
            let text = match read_bytes(&mut zip, &path)? {
                Some(b) => String::from_utf8(b).map_err(|_| IngestError::Encoding),
                None => Err(IngestError::InvalidEpub(format!("{path} is listed but missing"))),
            };
            documents.push(Document { path, text });
        }
        drop(zip);
        Ok(Self { bytes, documents, vertical_or_rtl })
    }

    /// Writes a copy with some documents replaced. Other entries are copied raw,
    /// so their compressed bytes are identical.
    pub fn write(&self, changed: &BTreeMap<String, String>) -> Result<Vec<u8>, IngestError> {
        let mut zip = ZipArchive::new(Cursor::new(self.bytes.as_slice()))?;
        let mut out = ZipWriter::new(Cursor::new(Vec::with_capacity(self.bytes.len())));
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        out.start_file("mimetype", stored)?;
        out.write_all(b"application/epub+zip")?;
        for i in 0..zip.len() {
            let file = zip.by_index_raw(i)?;
            let name = file.name()?.into_owned();
            if name == "mimetype" {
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
fn attributes(xml: &str, element: &str, names: &[&str]) -> Result<Vec<Vec<String>>, IngestError> {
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

/// Resolves a manifest link against the package document's folder.
fn resolve(opf_path: &str, href: &str) -> String {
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
