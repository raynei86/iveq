use iveq_ingest::{
    IngestError,
    append::append,
    book::*,
    compare::{Known, Row, compare, diff},
    epub::Epub,
    export::*,
};
use iveq_types::*;
use std::io::{Cursor, Write};

const QUOTES: ChineseQuotes = ChineseQuotes::Corner;
const VERTICAL: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="ja"><head><title>一</title></head><body><h1>第一章</h1><p><ruby>黒崎<rt>くろさき</rt></ruby>は「<em>待て</em>」と言った。</p></body></html>"#;

fn epub(pages: &[(&str, &[u8])]) -> Vec<u8> {
    let contents = "<navPoint><navLabel><text>第一章</text></navLabel></navPoint>";
    epub_with(pages, "<dc:title>吾輩</dc:title>", contents)
}

fn epub_with(pages: &[(&str, &[u8])], names: &str, contents: &str) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut put = |n: &str, b: &[u8]| {
        z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b).unwrap();
    };
    put("mimetype", b"application/epub+zip");
    put(
        "META-INF/container.xml",
        br#"<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>"#,
    );
    let mut opf = format!(
        r#"<package xmlns:dc="d"><metadata>{names}<dc:language>ja</dc:language></metadata><manifest><item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>"#
    );
    for (i, (n, _)) in pages.iter().enumerate() {
        opf.push_str(&format!(r#"<item id="p{i}" href="{n}" media-type="application/xhtml+xml"/>"#));
    }
    opf.push_str(r#"</manifest><spine toc="ncx" page-progression-direction="rtl">"#);
    (0..pages.len()).for_each(|i| opf.push_str(&format!(r#"<itemref idref="p{i}"/>"#)));
    opf.push_str("</spine></package>");
    put("OPS/book.opf", opf.as_bytes());
    put("OPS/toc.ncx", format!("<ncx><navMap>{contents}</navMap></ncx>").as_bytes());
    for (n, b) in pages {
        put(&format!("OPS/{n}"), b);
    }
    z.finish().unwrap().into_inner()
}

fn read(book: &[u8], path: &str) -> String {
    String::from_utf8(Epub::open(book.to_vec()).unwrap().read(path).unwrap().unwrap()).unwrap()
}

fn texts(b: &Book) -> Vec<Vec<&str>> {
    b.chapters.iter().map(|c| c.paragraphs.iter().map(|p| p.block.source_text.as_str()).collect()).collect()
}

fn translate(b: &Book, pairs: &[(&str, &str)], options: &ExportSettings) -> Vec<u8> {
    let paragraphs: Vec<_> = (b.chapters.iter().flat_map(|c| &c.paragraphs))
        .map(|p| ExportParagraph {
            notes: vec![],
            readings: vec![],
            doc_path: p.doc_path.clone(),
            span: p.block.span.clone(),
            source_text: p.block.source_text.clone(),
            token_map: p.block.token_map.clone(),
            translated: pairs.iter().find(|(s, _)| *s == p.block.source_text).map(|(_, t)| t.to_string()),
        })
        .collect();
    export(b.container.clone(), &b.repaired, &paragraphs, options).unwrap()
}

#[test]
fn vertical_japanese_becomes_a_readable_english_book() {
    let b = import_epub(epub(&[("text/a b.xhtml", VERTICAL.as_bytes())])).unwrap();
    assert_eq!(b.title, "吾輩");
    assert_eq!(b.guessed_lang, Some(SourceLang::Ja));
    assert_eq!(
        texts(&b),
        [vec!["吾輩", "第一章"], vec!["第一章", "黒崎は「[[TAG_02]]待て[[/TAG_02]]」と言った。"]]
            .map(|c| c.into_iter().map(|s| s.replace("TAG_02", "TAG_01")).collect::<Vec<_>>())
    );
    let out = translate(
        &b,
        &[
            ("吾輩", "I Am"),
            ("第一章", "Chapter 1"),
            ("黒崎は「[[TAG_01]]待て[[/TAG_01]]」と言った。", "“[[TAG_01]]Wait[[/TAG_01]],” said Kurosaki."),
        ],
        &ExportSettings {
            lang: TargetLang::En,
            layout: true,
            draft: true,
            modified: "2026-01-02T03:04:05Z".into(),
            quotes: QUOTES,
        },
    );
    let page = read(&out, "OPS/text/a b.xhtml");
    assert!(page.contains("<p class=\"iveq-p iveq-first\">“<em>Wait</em>,” said Kurosaki.</p>"), "{page}");
    assert!(page.contains(r#"xml:lang="en""#) && page.contains(r#" lang="en""#));
    assert!(page.contains(r#"href="../iveq-english.css"/></head>"#));
    let opf = read(&out, "OPS/book.opf");
    for want in ["[Draft] I Am", "<dc:language>en<", r#"direction="ltr""#, r#"href="iveq-english.css""#] {
        assert!(opf.contains(want), "{want} not in {opf}");
    }
    let ncx = read(&out, "OPS/toc.ncx");
    assert!(ncx.contains("<text>Chapter 1</text>") && !ncx.contains("iveq-english"));
    assert!(!read(&out, "OPS/iveq-english.css").contains("direction:"));
}

#[test]
fn broken_and_old_encodings_are_repaired_with_a_warning() {
    let messy = "<html><head><title/></head><body><p>一<br>二<p>三&nbsp;<b>四</p><a id=x/><img src=a.png></body>";
    let old = encoding_rs::SHIFT_JIS
        .encode("<?xml version=\"1.0\" encoding=\"Shift_JIS\"?><html><body><p>猫である</p></body></html>")
        .0
        .into_owned();
    let b = import_epub(epub(&[("m.xhtml", messy.as_bytes()), ("s.xhtml", &old)])).unwrap();
    assert_eq!(texts(&b)[1..], [vec!["一[[TAG_01/]]二", "三\u{a0}[[TAG_01]]四[[/TAG_01]]"], vec!["猫である"]]);
    assert_eq!(b.warnings.len(), 2);
    let page = read(
        &translate(
            &b,
            &[("猫である", "I am a cat")],
            &ExportSettings {
                lang: TargetLang::En,
                layout: false,
                draft: false,
                modified: "2026-01-02T03:04:05Z".into(),
                quotes: QUOTES,
            },
        ),
        "OPS/s.xhtml",
    );
    assert!(page.contains("I am a cat") && page.contains(r#"encoding="utf-8""#), "{page}");
}

#[test]
fn text_files_are_decoded_and_split_into_chapters() {
    let cases = [
        (
            encoding_rs::SHIFT_JIS,
            SourceLang::Ja,
            "まえがきです。\n\n第一章　旅立ち\n　朝だった。\n　彼は歩き出した。\n第二章\n　夜になった。そして誰もいなくなった。\n",
            "第一章　旅立ち",
        ),
        (
            encoding_rs::GB18030,
            SourceLang::Zh,
            "这是前言，写在故事开始之前。\n第1章 山门\n清晨，雾气弥漫在山谷之间。\n他推开了门。\n第2章 下山\n天黑了，路上没有一个人。\n",
            "第1章 山门",
        ),
        (
            encoding_rs::EUC_KR,
            SourceLang::Ko,
            "이것은 머리말입니다.\n제1장 시작\n아침이 밝았다. 그는 천천히 걷기 시작했다.\n마을은 조용했다.\n제2장 밤\n아무도 없었다.\n",
            "제1장 시작",
        ),
    ];
    for (enc, lang, text, heading) in cases {
        let b = import_text(&enc.encode(text).0, "本", &TextRules::default()).unwrap();
        assert_eq!(b.guessed_lang, Some(lang), "{}", b.encoding);
        // ch00, the title page, the foreword, and two chapters
        assert_eq!(b.chapters.len(), 4, "{:?}", texts(&b));
        assert_eq!(b.chapters[2].title.as_deref(), Some(heading));
        assert_eq!(b.chapters[2].paragraphs.len(), 3);
        assert_eq!(b.format, SourceFormat::Txt);
    }
}

#[test]
fn hard_wrapped_text_is_joined_at_blank_lines() {
    let line = "あ".repeat(30);
    let text = format!("{}\n\n{}", vec![line.clone(); 8].join("\n"), vec![line.clone(); 8].join("\n"));
    let b = import_text(text.as_bytes(), "t", &TextRules::default()).unwrap();
    assert_eq!(b.chapters[1].paragraphs.len(), 2);
    assert_eq!(b.chapters[1].paragraphs[0].block.source_text, line.repeat(8));
}

#[test]
fn html_keeps_pictures_and_inline_markup_but_no_scripts_or_links() {
    let html = r#"<h2>第一話</h2><p>前<a href="http://x/">リンク</a><i>斜</i></p><img src="p.png"><img src="../../secret.png"><script>bad()</script><p onclick="x()">後</p>"#;
    let b = import_html(html.as_bytes().to_vec(), "話", &|n| (n == "p.png").then(|| b"PNG".to_vec())).unwrap();
    let e = Epub::open(b.container.clone()).unwrap();
    let page = String::from_utf8(e.documents.last().unwrap().bytes.clone().unwrap()).unwrap();
    assert!(page.contains("<h1>第一話</h1>") && page.contains("<i>斜</i>"), "{page}");
    assert_eq!(page.matches("<img").count(), 1);
    for banned in ["http://x", "bad()", "onclick", "secret"] {
        assert!(!page.contains(banned), "{banned}");
    }
}

#[test]
fn empty_books_and_bad_rules_are_clear_errors() {
    assert!(matches!(import_text(b" \n \n", "x", &TextRules::default()), Err(IngestError::NoText)));
    let rules = TextRules { heading: Some("(".into()), ..Default::default() };
    assert!(matches!(import_text("あ".as_bytes(), "x", &rules), Err(IngestError::Rule(_))));
    let deep = format!("<html><body>{}あ{}</body></html>", "<div>".repeat(5000), "</div>".repeat(5000));
    // Hostile nesting must fail cleanly rather than overflow the stack.
    assert!(import_epub(epub(&[("d.xhtml", deep.as_bytes())])).is_err());
}

#[test]
fn pictures_are_found_where_they_are() {
    let page = |body: &str| format!("<html><body>{body}</body></html>");
    let art = page(r#"<svg xmlns:xlink="x"><image xlink:href="../OPS/img/a%20b.jpg"/></svg>"#);
    let text = page(r#"<p>一</p><img alt="x" src="img/c.png"/><img src="https://example.com/d.png"/><p>二</p>"#);
    let book = epub(&[("art.xhtml", art.as_bytes()), ("text.xhtml", text.as_bytes())]);
    let b = import_epub(book).unwrap();
    let pages = iveq_ingest::pictures::pages(b.container.clone(), &b.repaired).unwrap();
    assert_eq!(pages[0].0, "OPS/art.xhtml");
    assert_eq!(pages[0].1[0].file, "OPS/img/a b.jpg");
    // Nothing is ever fetched from the internet.
    assert_eq!(pages[1].1.len(), 1);
    assert_eq!(pages[1].1[0].file, "OPS/img/c.png");
    let spans: Vec<_> = b.chapters[1].paragraphs.iter().map(|p| p.block.span.clone()).collect();
    assert!(spans[0].end <= pages[1].1[0].at && pages[1].1[0].at < spans[1].start);
}

#[test]
fn the_named_cover_is_offered_before_other_pictures() {
    // Every picture consists of its own name.
    let files: [(&str, &[u8]); 6] = [
        (
            "a.xhtml",
            br#"<html><body><p><img src="one.png"/></p><p><img src="one.png"/><img src="gone.png"/></p></body></html>"#,
        ),
        ("b.xhtml", br#"<html><body><p><img src="two.png"/></p></body></html>"#),
        ("front.xhtml", br#"<html><body><svg xmlns:xlink="x"><image xlink:href="front%201.jpg"/></svg></body></html>"#),
        ("one.png", b"one"),
        ("two.png", b"two"),
        ("front 1.jpg", b"front"),
    ];
    let e = Epub::open(epub(&files)).unwrap();
    let offered = |manifest: &str, rest: &str| {
        let opf = e.opf.replace("</metadata>", &format!("{rest}</metadata>"));
        let opf = opf.replace("</manifest>", &format!("{manifest}</manifest>"));
        let book = e.write(&[(e.opf_path.clone(), opf)].into(), &Default::default()).unwrap();
        let mut seen = vec![];
        let none = iveq_ingest::pictures::cover(book, &Default::default(), |b, named| {
            seen.push(format!("{}{}", String::from_utf8_lossy(b), if named { "!" } else { "" }));
            None::<()>
        });
        assert_eq!(none.unwrap(), None);
        seen.retain(|s| !s.starts_with('<'));
        seen
    };
    assert_eq!(offered("", ""), ["one", "two", "front"]);
    let item = |more: &str| format!(r#"<item id="c" href="front%201.jpg" media-type="image/jpeg"{more}/>"#);
    let named = ["front!", "one", "two"];
    assert_eq!(offered(&item(r#" properties="cover-image""#), ""), named);
    assert_eq!(offered(&item(""), r#"<meta content="c" name="cover"/>"#), named);
    assert_eq!(offered(&item(""), r#"<meta name="cover" content="front%201.jpg"/>"#), named);
    // A page instead of a picture.
    assert_eq!(offered("", r#"<meta name="cover" content="p2"/>"#), named);
    assert_eq!(offered("", r#"<guide><reference type="cover" href="front.xhtml#x"/></guide>"#), named);
    // A name that leads nowhere is no name.
    assert_eq!(offered("", r#"<meta name="cover" content=""/>"#), ["one", "two", "front"]);
    let missing = r#"<item id="c" href="no.jpg" media-type="image/jpeg" properties="cover-image"/>"#;
    assert_eq!(offered(missing, ""), ["one", "two", "front"]);
    let drawn = r#"<item id="c" href="c.svg" media-type="image/svg+xml" properties="cover-image"/>"#;
    assert!(offered(drawn, "").is_empty());
}

#[test]
fn chapters_are_added_without_touching_the_old_ones() {
    let page =
        |t: &str| format!("<html><head><title>x</title></head><body><h1>{t}</h1><p>{t}の本文。</p></body></html>");
    let nav = r#"<html xmlns:epub="e"><body><nav epub:type="toc"><ol><li><a href="a.xhtml">一</a><ol><li><a href="a.xhtml">節</a></li></ol></li></ol></nav><nav epub:type="landmarks"><ol><li><a href="a.xhtml">始</a></li></ol></nav></body></html>"#;
    let epub2 = epub(&[("a.xhtml", page("一").as_bytes())]);
    let epub3 = {
        let b = epub(&[("a.xhtml", page("一").as_bytes()), ("nav.xhtml", nav.as_bytes())]);
        let e = Epub::open(b).unwrap();
        let opf = e.opf.replace(r#"id="p1" href"#, r#"id="p1" properties="nav" href"#);
        e.write(&[(e.opf_path.clone(), opf)].into(), &Default::default()).unwrap()
    };
    let txt = "第二章　続き\n　新しい話だ。\n第三章　終わり\n　もう終わりだ。\n".as_bytes();
    let built = || import_text(txt, "本", &TextRules::default()).unwrap();
    let html = import_html(
        "<h1>第二章</h1><p>絵の前。</p><img src='p.png'><h1>第三章</h1><p>最後。</p>".as_bytes().to_vec(),
        "話",
        &|_| Some(b"PNG".to_vec()),
    );
    let messy = "<html><body><h1>第二章</h1><p>一<br>二<p>三</body>";
    let spaced =
        import_epub(epub(&[("text/b &c.xhtml", messy.as_bytes()), ("d.xhtml", page("四").as_bytes())])).unwrap();
    let first = import_text("第一章　始まり\n　昔の話だ。\n".as_bytes(), "本", &TextRules::default()).unwrap();
    for (name, old) in [("epub2", epub2), ("epub3", epub3), ("txt", first.container)] {
        let before = import_epub(old.clone()).unwrap();
        for new in [built(), import_html_again(&html), import_epub(spaced.container.clone()).unwrap()] {
            let titles: Vec<_> = new.chapters[1..].iter().map(|c| c.title.clone()).collect();
            let take = (1..new.chapters.len()).collect();
            let a = append(old.clone(), before.repaired.clone(), new, &take).unwrap();
            // Reading the result as a book finds what was promised.
            let after = import_epub(a.container.clone()).unwrap();
            let n = before.chapters.len();
            assert_eq!(after.chapters[n..].iter().map(|c| c.title.clone()).collect::<Vec<_>>(), titles, "{name}");
            let was = texts(&before);
            assert_eq!(texts(&after)[1..n], was[1..], "{name}");
            for c in &before.chapters[1..] {
                let path = &c.paragraphs[0].doc_path;
                assert_eq!(read(&old, path), read(&a.container, path));
            }
            // Old labels are where the shifts say, and the new ones are all there.
            let mut front: Vec<(String, usize, String)> = (before.chapters[0].paragraphs.iter())
                .map(|p| {
                    let s = p.block.span.start;
                    let by: usize = a.shifts.iter().filter(|x| x.path == p.doc_path && x.at <= s).map(|x| x.by).sum();
                    (p.doc_path.clone(), s + by, p.block.source_text.clone())
                })
                .collect();
            front
                .extend(a.labels.iter().map(|p| (p.doc_path.clone(), p.block.span.start, p.block.source_text.clone())));
            let mut found: Vec<_> = (after.chapters[0].paragraphs.iter())
                .map(|p| (p.doc_path.clone(), p.block.span.start, p.block.source_text.clone()))
                .collect();
            front.sort();
            found.sort();
            assert_eq!(front, found, "{name}");
            assert!(!a.labels.is_empty());
            // The whole thing exports, also a second time over.
            let paragraphs: Vec<_> = (a.chapters.iter().flat_map(|c| &c.paragraphs).chain(&a.labels))
                .map(|p| ExportParagraph {
                    notes: vec![],
                    readings: vec![],
                    doc_path: p.doc_path.clone(),
                    span: p.block.span.clone(),
                    source_text: p.block.source_text.clone(),
                    token_map: p.block.token_map.clone(),
                    translated: Some(p.block.source_text.clone()),
                })
                .collect();
            let options = ExportSettings {
                lang: TargetLang::En,
                layout: true,
                draft: false,
                modified: "2026-01-02T03:04:05Z".into(),
                quotes: QUOTES,
            };
            let out = export(a.container.clone(), &a.repaired, &paragraphs, &options).unwrap();
            assert_eq!(import_epub(out).unwrap().chapters.len(), after.chapters.len());
            let twice = append(a.container, a.repaired, built(), &[2].into()).unwrap();
            assert_eq!(import_epub(twice.container).unwrap().chapters.len(), after.chapters.len() + 1);
        }
    }
}

fn import_html_again(b: &Result<Book, IngestError>) -> Book {
    let mut again = import_epub(b.as_ref().unwrap().container.clone()).unwrap();
    // As for every built book, the title page is not a chapter.
    let title = again.chapters.remove(1);
    again.chapters[0].paragraphs.extend(title.paragraphs);
    again
}

#[test]
fn known_chapters_are_recognised() {
    let chapter = |n: usize| (0..10).map(|p| format!("第{n}章の{p}番目の段落です。")).collect::<Vec<_>>();
    let book: Vec<_> = (1..=5).map(chapter).chain([vec!["発行者：山田出版社".to_string()]]).collect();
    // Only new chapters, ending in the same copyright page as before.
    let volume: Vec<_> = (6..=8).map(chapter).chain([book[5].clone()]).collect();
    assert_eq!(compare(&book, &volume), [Known::New, Known::New, Known::New, Known::Same(5)]);
    // Everything again, with a correction, other spacing and a chapter in between.
    let mut again: Vec<_> = (1..=7).map(chapter).collect();
    again[1][4] = "第2章の4番目の段落でした。".into();
    again[2][0].push('\u{3000}');
    again.insert(3, chapter(99));
    let want = [
        Known::Same(0),
        Known::Changed(1),
        Known::Same(2),
        Known::Unplaced,
        Known::Same(3),
        Known::Same(4),
        Known::New,
        Known::New,
    ];
    assert_eq!(compare(&book, &again), want);

    let rows = diff(&book[1], &again[1]);
    assert_eq!((&rows[0], &rows[2]), (&Row::Same(4), &Row::Same(5)));
    let Row::Differs(Some(old), Some(new)) = &rows[1] else { panic!("{rows:?}") };
    assert_eq!(old.iter().map(|x| x.0.as_str()).collect::<String>(), book[1][4]);
    assert!(new.contains(&("した".into(), true)) || new.iter().any(|x| x.1), "{new:?}");
    assert!(!new[0].1, "the start is the same");
}

#[test]
fn a_chinese_export_is_marked_as_chinese() {
    let b = import_epub(epub(&[("a.xhtml", VERTICAL.as_bytes())])).unwrap();
    let options = ExportSettings {
        lang: TargetLang::ZhHans,
        layout: true,
        draft: true,
        modified: "2026-01-02T03:04:05Z".into(),
        quotes: QUOTES,
    };
    let out = translate(&b, &[("吾輩", "我是"), ("第一章", "第1章")], &options);
    let page = read(&out, "OPS/a.xhtml");
    assert!(page.contains(r#"xml:lang="zh-CN""#) && page.contains(r#"href="iveq-chinese.css""#), "{page}");
    let opf = read(&out, "OPS/book.opf");
    for want in ["【草稿】我是", "<dc:language>zh-CN<", r#"direction="ltr""#, r#"id="iveq-chinese""#] {
        assert!(opf.contains(want), "{want} not in {opf}");
    }
    let css = read(&out, "OPS/iveq-chinese.css");
    assert!(css.contains("horizontal-tb") && css.contains("Songti SC"));
}

#[test]
fn an_indent_before_a_tag_does_not_reach_english() {
    let page = "<html><body><p>　<ruby>黒崎<rt>くろさき</rt></ruby>だ。</p><p>　<b>　待て。</b></p><p>前　<i>後</i></p></body></html>";
    let b = import_epub(epub(&[("a.xhtml", page.as_bytes())])).unwrap();
    let pairs = [
        ("黒崎だ。", "Kurosaki."),
        ("　待て。", "Wait"),
        ("前　[[TAG_01]]後[[/TAG_01]]", "Before　[[TAG_01]]after[[/TAG_01]]"),
    ];
    let run = |lang, layout| {
        read(
            &translate(
                &b,
                &pairs,
                &ExportSettings { lang, layout, draft: false, modified: "2026-01-02T03:04:05Z".into(), quotes: QUOTES },
            ),
            "OPS/a.xhtml",
        )
    };
    let english = run(TargetLang::En, true);
    assert!(english.contains("<p class=\"iveq-p\">Kurosaki.</p><p class=\"iveq-p\"><b>Wait</b></p>"), "{english}");
    assert!(run(TargetLang::En, false).contains("<p>　Kurosaki.</p>"));
}

#[test]
fn a_byte_order_mark_does_not_move_the_text() {
    let page = "\u{feff}<html><head><title>一</title></head><body><p>猫である。</p></body></html>";
    let b = import_epub(epub(&[("a.xhtml", page.as_bytes())])).unwrap();
    assert_eq!(texts(&b)[1], ["猫である。"]);
    let options = |layout| ExportSettings {
        lang: TargetLang::En,
        layout,
        draft: false,
        modified: "2026-01-02T03:04:05Z".into(),
        quotes: QUOTES,
    };
    let run = |layout| read(&translate(&b, &[("猫である。", "I am a cat.")], &options(layout)), "OPS/a.xhtml");
    assert_eq!(run(false), page.replace("猫である。", "I am a cat."));
    assert!(run(true).starts_with("<?xml") && run(true).contains(">I am a cat.</p></body>"));
}

#[test]
fn readings_stand_above_their_words_in_chinese_only() {
    let b = import_html("<h1>単独の剣士</h1><p>「<b>単独</b>だ」</p>".as_bytes().to_vec(), "x", &|_| None).unwrap();
    let run = |lang| {
        let paragraphs: Vec<_> = (b.chapters.iter().flat_map(|c| &c.paragraphs))
            .map(|p| ExportParagraph {
                notes: vec![],
                doc_path: p.doc_path.clone(),
                span: p.block.span.clone(),
                source_text: p.block.source_text.clone(),
                token_map: p.block.token_map.clone(),
                translated: Some(p.block.source_text.replace("単独", "单人").replace("の剣士", "剑士")),
                // Gone, inside another one, and in need of escaping.
                readings: [("没有", "x"), ("单人", "Solo & Co"), ("单", "x")].map(|(a, b)| (a.into(), b.into())).into(),
            })
            .collect();
        let modified = "2026-01-02T03:04:05Z".into();
        let options = ExportSettings { lang, layout: true, draft: false, modified, quotes: QUOTES };
        let book = Epub::open(export(b.container.clone(), &b.repaired, &paragraphs, &options).unwrap()).unwrap();
        let pages = book.documents.iter().filter_map(|d| Some(String::from_utf8(d.bytes.clone()?).unwrap()));
        (pages.collect::<String>(), book.opf)
    };
    let (pages, _) = run(TargetLang::ZhHans);
    let ruby = "<ruby>单人<rp>（</rp><rt>Solo &amp; Co</rt><rp>）</rp></ruby>";
    assert!(pages.contains(&format!("<b>{ruby}</b>")) && pages.contains(&format!("{ruby}剑士</h1>")), "{pages}");
    assert!(pages.contains("<title>单人剑士</title>") || !pages.contains("<title>单人（"), "{pages}");
    assert!(!run(TargetLang::En).0.contains("<ruby>"));
}

#[test]
fn notes_get_numbers_a_page_and_a_line_in_the_contents() {
    let page = r#"<html><head><title>x</title></head><body><h1>第一章　蟹</h1><p>「<b>単独</b>。」</p><p><a href="https://a.b/">単独</a></p><p>朝だ。</p></body></html>"#;
    let b = import_epub(epub(&[("a.xhtml", page.as_bytes())])).unwrap();
    let run = |noted: bool, layout: bool| {
        let paragraphs: Vec<_> = (b.chapters.iter().flat_map(|c| &c.paragraphs))
            .map(|p| ExportParagraph {
                readings: vec![],
                notes: (["Alone", "Crab", "gone"].iter().filter(|_| noted))
                    .map(|w| (w.to_string(), format!("\"{w}\" & more\nLine two")))
                    .collect(),
                doc_path: p.doc_path.clone(),
                span: p.block.span.clone(),
                source_text: p.block.source_text.clone(),
                token_map: p.block.token_map.clone(),
                translated: Some(
                    (p.block.source_text.replace("単独", "Alone").replace("第一章　蟹", "Chapter 1: Crab"))
                        .replace(['「', '」'], "\"")
                        .replace('。', "."),
                ),
            })
            .collect();
        let modified = "2026-01-02T03:04:05Z".into();
        let options = ExportSettings { lang: TargetLang::En, layout, draft: false, modified, quotes: QUOTES };
        export(b.container.clone(), &b.repaired, &paragraphs, &options).unwrap()
    };
    let book = run(true, true);
    let page = read(&book, "OPS/a.xhtml");
    let number = |n: u32| {
        format!(
            "<sup class=\"iveq-ref\"><a epub:type=\"noteref\" role=\"doc-noteref\" id=\"iveq-ref-{n}\" href=\"iveq-notes.xhtml#iveq-note-{n}\">{n}</a></sup>"
        )
    };
    assert!(page.contains(&format!("Chapter 1: Crab{}</h1>", number(1))), "{page}");
    assert!(page.contains(&format!("“<b>Alone{}</b>.”", number(2))), "{page}");
    assert!(page.contains(&format!("Alone</a>{}", number(3))), "a link holds no other link: {page}");
    let notes = read(&book, "OPS/iveq-notes.xhtml");
    assert!(notes.contains("<b>Crab</b> “Crab” &amp; more</p><p>Line two</p></aside>"), "{notes}");
    assert_eq!(notes.matches("<aside").count(), 3, "a note whose words are gone is left out");
    let opened = Epub::open(book).unwrap();
    assert!(opened.opf.contains("<itemref idref=\"iveq-notes\"/>"), "{}", opened.opf);
    let nav = String::from_utf8(opened.read("OPS/iveq-nav.xhtml").unwrap().unwrap()).unwrap();
    assert!(nav.contains(">Chapter 1: Crab</a>") && nav.contains(">Translator’s Notes</a>"), "{nav}");

    // Without notes there is no page, and without layout changes nothing is added.
    let plain = Epub::open(run(false, true)).unwrap();
    assert!(!plain.opf.contains("iveq-notes") && plain.read("OPS/iveq-notes.xhtml").unwrap().is_none());
    assert_eq!(read(&run(true, false), "OPS/a.xhtml"), read(&run(false, false), "OPS/a.xhtml"));
}

/// Why each page would be left out of 雨の本 by 橘 公司. A page is its paragraphs, separated
/// by " / ", and its line in the contents, if any.
fn left_out(pages: &[(&str, &str)]) -> Vec<Option<LeftOut>> {
    let files: Vec<(String, String)> = (pages.iter().enumerate())
        .map(|(i, (text, _))| {
            let text: String = text.split(" / ").map(|p| format!("<p>{p}</p>")).collect();
            (format!("{i}.xhtml"), format!("<html><body>{text}</body></html>"))
        })
        .collect();
    let contents: String = (pages.iter().enumerate())
        .filter(|(_, (_, label))| !label.is_empty())
        .map(|(i, (_, label))| {
            format!(r#"<navPoint><navLabel><text>{label}</text></navLabel><content src="{i}.xhtml"/></navPoint>"#)
        })
        .collect();
    let files: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), b.as_bytes())).collect();
    let names = "<dc:title>雨の本</dc:title><dc:creator>橘 公司</dc:creator>";
    let book = import_epub(epub_with(&files, names, &contents)).unwrap();
    book.chapters[1..].iter().map(|c| c.left_out).collect()
}

/// The same for one page of a book that also has a story.
fn why(text: &str, label: &str) -> Option<LeftOut> {
    left_out(&[(text, label), (&"雨は夜になっても止まなかった。".repeat(40), "第一章")])[0]
}

const NOTICE: &str = "本作品の全部または一部を無断で複製、転載、配信することを禁止します。";

#[test]
fn front_pages_are_recognised() {
    for (text, kind) in [
        ("雨の本 / 橘 公司 / 富士見ファンタジア文庫", LeftOut::TitlePage),
        (NOTICE, LeftOut::Copyright),
        ("口絵・本文イラスト つなこ", LeftOut::Credits),
        ("ＣＯＮＴＥＮＴＳ / 序章 / 第一章", LeftOut::Contents),
        ("Guide / 表紙 / 目次 / 扉 / 本文", LeftOut::Contents),
        ("制作信息 / 作者：伏见つかさ / 译者：周庭旭 / 仅供学习交流。", LeftOut::Credits),
        ("作者：伏见つかさ / 插画：かんざきひろ", LeftOut::Credits),
        ("발행 2015년 / 무단 전재와 무단 복제를 금합니다.", LeftOut::Copyright),
        // Seen in real books.
        ("本書に掲載されているコンテンツの著作権およびその他の権利は、すべて当社に帰属します。", LeftOut::Copyright),
        ("RUDOLPH THE RED-NOSED REINDEER / by Johnny Marks / (c) 1949 St. Nicholas Music", LeftOut::Copyright),
        ("口絵・本文イラスト　橘 公司", LeftOut::Credits),
        ("翻译信息 / 作者：伏见司 / 仅供个人学习。", LeftOut::Credits),
        ("制作者 / Solar518", LeftOut::Credits),
        ("目次 / 幸福な街 / 「愛の指輪」", LeftOut::Contents),
        ("未经许可，不得转载。", LeftOut::Copyright),
        ("本作品は著作権法で保護されています。複製はできません。", LeftOut::Copyright),
    ] {
        assert_eq!(why(text, ""), Some(kind), "{text}");
    }
}

#[test]
fn back_pages_are_recognised() {
    for (text, label, kind) in [
        ("電撃文庫 / 発行 2015年12月1日", "奥付", LeftOut::Copyright),
        ("橘 公 司 / 先日ついにソロ居酒屋を強行しました。", "", LeftOut::Author),
        ("作者介绍 / 1981年出生。", "", LeftOut::Author),
        ("橘 公司〈たちばな・こうし〉 / 1981年生まれ。", "", LeftOut::Author),
        ("橘 公司〈たちばな・こうし〉", "", LeftOut::Author),
        ("初出一覧 / 「ひたぎクラブ」『メフィスト』掲載。", "", LeftOut::Copyright),
        ("著者／古宮九時 / イラスト／chibi / 2019年9月10日 発行", "", LeftOut::Credits),
    ] {
        assert_eq!(why(text, label), Some(kind), "{text}");
    }
}

#[test]
fn story_is_never_left_out() {
    let long = format!("{NOTICE} / {}", "雨は夜になっても止まなかった。".repeat(100));
    for text in [
        "無限の蒼穹に浮かぶ巨大な石と鉄の城。それがこの世界の全てだ。",
        "「無断転載は著作権法で禁止です」 / と彼は言った。",
        "第一話 / ひたぎクラブ",
        "あとがき / 橘 公司です。著作権法の話を少し。",
        "简介 / 我的女王妹妹居然是妹控？",
        "橘 公司의 비는 그치지 않았다.",
        "雨の本 / 橘 公司 / 简介 / 我的女王妹妹居然是妹控",
        &long,
        // Such words are also ordinary prose.
        "他停下了脚步。 / 未经许可，任何人不得踏入这片森林。",
        "屏幕上显示有未经授权的访问。",
        "父は著作権法を専門とする弁護士だった。",
        "그는 저작권법을 공부했다.",
        "第一章 / 版权所有，这四个字让他愣住了。",
        // Not every book has corner brackets around speech.
        "\"版权所有是什么意思？\" / 她问。",
        "―― 無断転載だ、と彼は言った。",
        "‘版权所有’ / 她念道。",
        // The title page of a chapter, also when the book has the same name.
        "第三章 / 雨の本",
        "第三章 / グランドデザイン",
        "Chapter 3 / 雨の本 / 橘 公司",
    ] {
        assert_eq!(why(text, ""), None, "{text}");
    }
}

#[test]
fn a_title_may_look_like_a_sentence() {
    let page = "<html><body><p>雨よ、止め！</p><p>01</p><p>作者：橘</p></body></html>";
    let story = format!("<html><body><p>{}</p></body></html>", "雨は夜になっても止まなかった。".repeat(40));
    let files = [("0.xhtml", page.as_bytes()), ("1.xhtml", story.as_bytes())];
    let book = import_epub(epub_with(&files, "<dc:title>雨よ、止め！01</dc:title>", "")).unwrap();
    assert_eq!(book.chapters[1].left_out, Some(LeftOut::TitlePage));
}

#[test]
fn a_file_of_nothing_but_such_pages_is_kept() {
    assert_eq!(left_out(&[("雨の本 / 橘 公司", ""), (NOTICE, "")]), [None, None]);
    // The title page that iveq makes for other files is not a page of the book.
    let b = import_html("<h1>奥付</h1><p>2015年</p>".into(), "雨", &|_| None).unwrap();
    assert_eq!(b.chapters[1].left_out, None);
}

#[test]
fn text_files_are_marked_too() {
    let html = "<h1>制作信息</h1><p>作者：伏见つかさ</p><h1>第1章</h1><p>雨下了一整夜。</p><h1>奥付</h1><p>2015年</p>";
    let b = import_html(html.as_bytes().to_vec(), "雨", &|_| None).unwrap();
    let marks: Vec<_> = b.chapters[1..].iter().map(|c| c.left_out).collect();
    assert_eq!(marks, [Some(LeftOut::Credits), None, Some(LeftOut::Copyright)]);
}
