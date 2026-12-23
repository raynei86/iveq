//! Writes small translated books of every kind, for EPUBCheck.
//! Usage: cargo run -p iveq-ingest --example samples -- OUTPUT_FOLDER

use iveq_ingest::{book::*, export::*};
use iveq_types::TargetLang;
use std::io::{Cursor, Write};

const PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R', 0, 0, 0, 1, 0, 0, 0, 1, 8,
    0, 0, 0, 0, 0x3a, 0x7e, 0x9b, 0x55, 0, 0, 0, 0x0a, b'I', b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0xf8, 0x0f, 0, 1, 1,
    1, 0, 0x1b, 0xb6, 0xee, 0x56, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
];

const CSS: &str = ".vrtl { writing-mode: vertical-rl; -epub-writing-mode: vertical-rl; }\n.hltr { writing-mode: horizontal-tb; }\n.sesame { -epub-text-emphasis-style: sesame; text-emphasis-style: sesame; }\n.right { text-align: right; }\n";

const BODY: &str = r#"<p>第一章　蟹</p>
<p><br/></p>
<p>１</p>
<p><br/></p>
<p>　<ruby>黒崎<rt>くろさき</rt></ruby>は「<span class="sesame">待て</span>」と言った。</p>
<p>「………」</p>
<p><br/></p>
<p><br/></p>
<p>　翌朝になった。</p>
<p><img src="a.png" alt=""/></p>
<p class="right">　おわり</p>
<p>＊　＊　＊</p>
<p>　もう一度。</p>
"#;

fn package(epub3: bool) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let mut put = |n: &str, b: &[u8]| {
        let o = if n == "mimetype" { options.compression_method(zip::CompressionMethod::Stored) } else { options };
        z.start_file(n, o).unwrap();
        z.write_all(b).unwrap();
    };
    put("mimetype", b"application/epub+zip");
    put(
        "META-INF/container.xml",
        br#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
    );
    let (version, modified, nav) = if epub3 {
        (
            "3.0",
            "<meta refines=\"#t\" property=\"file-as\">バケモノ</meta><meta property=\"dcterms:modified\">2020-01-01T00:00:00Z</meta>",
            "<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>",
        )
    } else {
        (
            "2.0",
            "<meta name=\"primary-writing-mode\" content=\"vertical-rl\"/><meta name=\"cover\" content=\"img\"/>",
            "",
        )
    };
    let direction = if epub3 { " page-progression-direction=\"rtl\"" } else { "" };
    put(
        "OPS/book.opf",
        format!(
            r##"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="{version}" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:iveq:sample</dc:identifier><dc:title id="t">化け物</dc:title><dc:creator>作者</dc:creator><dc:language>ja</dc:language>{modified}</metadata>
<manifest><item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/><item id="css" href="a.css" media-type="text/css"/><item id="img" href="a.png" media-type="image/png"/><item id="p1" href="p1.xhtml" media-type="application/xhtml+xml"/><item id="p2" href="p2.xhtml" media-type="application/xhtml+xml"/>{nav}</manifest>
<spine toc="ncx"{direction}><itemref idref="p1"/><itemref idref="p2"/></spine></package>"##
        )
        .as_bytes(),
    );
    put(
        "OPS/toc.ncx",
        r#"<?xml version="1.0" encoding="utf-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><head><meta name="dtb:uid" content="urn:iveq:sample"/></head><docTitle><text>化け物</text></docTitle><navMap><navPoint id="n1" playOrder="1"><navLabel><text>第一章　蟹</text></navLabel><content src="p1.xhtml"/></navPoint></navMap></ncx>"#
            .as_bytes(),
    );
    let doctype = if epub3 {
        "<!DOCTYPE html>"
    } else {
        "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">"
    };
    let html = |body: &str| {
        // Ruby is not part of EPUB 2 pages.
        let body =
            if epub3 { body.to_string() } else { body.replace("<ruby>黒崎<rt>くろさき</rt></ruby>", "黒崎") };
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n{doctype}\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xml:lang=\"ja\" class=\"vrtl\"><head><title>化け物</title><link rel=\"stylesheet\" type=\"text/css\" href=\"a.css\"/></head><body><div>{body}</div></body></html>"
        )
        .replace(" class=\"vrtl\"", if epub3 { " class=\"vrtl\"" } else { "" })
    };
    put("OPS/p1.xhtml", html(BODY).as_bytes());
    put("OPS/p2.xhtml", html(&BODY.replace("第一章　蟹", "第二章　猿")).as_bytes());
    if epub3 {
        put(
            "OPS/nav.xhtml",
            r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>目次</title></head><body><nav epub:type="toc"><h1>目次</h1><ol><li><a href="p1.xhtml">第一章　蟹</a></li></ol></nav><nav epub:type="landmarks"><ol><li><a epub:type="bodymatter" href="p1.xhtml">本文</a></li></ol></nav></body></html>"#
                .as_bytes(),
        );
    }
    put("OPS/a.css", CSS.as_bytes());
    put("OPS/a.png", PNG);
    z.finish().unwrap().into_inner()
}

/// The same markers around stand-in words.
fn words(source: &str, lang: TargetLang) -> String {
    let word = if lang == TargetLang::En { "\"Wait -- it's here...\" " } else { "“等等。”" };
    let markers: String = iveq_types::pieces(source)
        .into_iter()
        .map(|p| match p {
            iveq_types::Piece::Text(_) => word.to_string(),
            iveq_types::Piece::Open(i) => format!("[[TAG_{i}]]"),
            iveq_types::Piece::Close(i) => format!("[[/TAG_{i}]]"),
            iveq_types::Piece::Void(i) => format!("[[TAG_{i}/]]"),
        })
        .collect();
    markers.trim().to_string()
}

fn main() {
    let folder = std::env::args().nth(1).expect("OUTPUT_FOLDER");
    std::fs::create_dir_all(&folder).unwrap();
    let text = "まえがき。\n第一章　旅立ち\n　朝だった。\n　彼は歩いた。\n第二章\n　夜だった。\n";
    let html = "<h1>第一章</h1><p>朝<i>だった</i>。</p><img src='a.png'><h1>第二章</h1><p>夜<br>だった。</p>"
        .as_bytes()
        .to_vec();
    let books = [
        ("epub2", import_epub(package(false)).unwrap()),
        ("epub3", import_epub(package(true)).unwrap()),
        ("txt", import_text(text.as_bytes(), "本", &TextRules::default()).unwrap()),
        ("html", import_html(html, "話", &|_| Some(PNG.to_vec())).unwrap()),
    ];
    for (name, book) in &books {
        for lang in [TargetLang::En, TargetLang::ZhHans] {
            let paragraphs: Vec<_> = (book.chapters.iter().flat_map(|c| &c.paragraphs))
                .map(|p| ExportParagraph {
                    notes: vec![
                        ("等等".into(), "\"A & B\"\n第二行".into()),
                        ("Wait".into(), "It's a pun.\nMore.".into()),
                    ],
                    readings: vec![("等等".into(), "Wait & see".into())],
                    doc_path: p.doc_path.clone(),
                    span: p.block.span.clone(),
                    source_text: p.block.source_text.clone(),
                    token_map: p.block.token_map.clone(),
                    translated: Some(words(&p.block.source_text, lang)),
                })
                .collect();
            let settings = ExportSettings {
                lang,
                layout: true,
                draft: false,
                modified: "2026-01-02T03:04:05Z".into(),
                quotes: iveq_types::ChineseQuotes::Corner,
            };
            let out = export(book.container.clone(), &book.repaired, &paragraphs, &settings).unwrap();
            std::fs::write(format!("{folder}/{name}-{}.epub", lang.as_str()), out).unwrap();
        }
    }
}
