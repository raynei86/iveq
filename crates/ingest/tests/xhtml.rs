use iveq_ingest::{IngestError, epub::Epub, xhtml::*};
use iveq_types::*;
use proptest::prelude::*;
use std::io::{Cursor, Write};

fn texts(src: &str) -> Vec<String> {
    find_blocks(src).unwrap().into_iter().map(|b| b.source_text).collect()
}

#[test]
fn wrappers_are_hidden_and_inline_markup_becomes_tokens() {
    let src = r#"<body><p class="a"><span class="x">「<em>待て</em>」<br/>と<b>彼</b></span></p></body>"#;
    let b = &find_blocks(src).unwrap()[0];
    assert_eq!(b.source_text, "「[[TAG_01]]待て[[/TAG_01]]」[[TAG_02/]]と[[TAG_03]]彼[[/TAG_03]]");
    let en = "[[TAG_03]]He[[/TAG_03]] said: “[[TAG_01]]Wait & see[[/TAG_01]]”[[TAG_02/]]";
    let out = splice(src, vec![(b.span.clone(), restore(&b.source_text, &b.token_map, en).unwrap())]).unwrap();
    assert_eq!(
        out,
        r#"<body><p class="a"><span class="x"><b>He</b> said: “<em>Wait &amp; see</em>”<br/></span></p></body>"#
    );
}

#[test]
fn ruby_keeps_the_base_text_and_remembers_the_reading() {
    let b = &find_blocks("<p>私は<ruby>黒崎<rp>(</rp><rt>くろさき</rt><rp>)</rp></ruby>だ</p>").unwrap()[0];
    assert_eq!(b.source_text, "私は黒崎だ");
    assert!(
        b.token_map
            .values()
            .any(|t| matches!(t, TokenDef::Ruby { base, reading, .. } if base == "黒崎" && reading == "くろさき"))
    );
}

#[test]
fn note_markers_images_and_literal_tokens_are_single_tokens() {
    assert_eq!(
        texts(r##"<p>本文<a href="#n1"><sup>1</sup></a>と<img src="a.png"/>と[[TAG_07]]だ</p>"##),
        ["本文[[TAG_01/]]と[[TAG_02/]]と[[TAG_03/]]だ"]
    );
}

#[test]
fn mixed_content_and_line_break_paragraphs_are_split() {
    assert_eq!(texts("<div>前<p>中</p>後</div>"), ["前", "中", "後"]);
    assert_eq!(texts("<div>一<br/>二<br/><br/>三<br/>四</div>"), ["一", "二", "三", "四"]);
    assert_eq!(texts("<p>一<br/>二</p>"), ["一[[TAG_01/]]二"]);
    assert_eq!(texts("<table><tr><td>甲</td><td> </td><td>乙</td></tr></table>"), ["甲", "乙"]);
}

#[test]
fn kinds_follow_the_markup() {
    let src =
        r#"<body xmlns:epub="x"><h2>題</h2><ul><li>項</li></ul><aside epub:type="footnote"><p>注</p></aside></body>"#;
    let kinds: Vec<_> = find_blocks(src).unwrap().iter().map(|b| b.kind).collect();
    assert_eq!(kinds, [ParagraphKind::Heading, ParagraphKind::ListItem, ParagraphKind::Footnote]);
}

#[test]
fn damaged_tokens_and_malformed_documents_fail_loudly() {
    let b = &find_blocks("<p>あ<em>い</em></p>").unwrap()[0];
    assert!(matches!(restore(&b.source_text, &b.token_map, "a b"), Err(IngestError::Tokens(_))));
    for bad in ["<p>a", "<p>a</div>", "</p>"] {
        assert!(matches!(find_blocks(bad), Err(IngestError::Malformed { .. })), "{bad}");
    }
}

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (n, b) in files {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[test]
fn hostile_and_protected_archives_are_refused() {
    let zeros = vec![0u8; 20 << 20];
    assert!(matches!(Epub::open(zip(&[("bomb", &zeros)])), Err(IngestError::UnsafeArchive(_))));
    assert!(matches!(Epub::open(zip(&[("../evil", b"x")])), Err(IngestError::UnsafeArchive(_))));
    let drm = br#"<e><EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes256-cbc"/></e>"#;
    assert!(matches!(Epub::open(zip(&[("META-INF/encryption.xml", drm)])), Err(IngestError::Drm)));
    assert!(Epub::open(b"not a zip".to_vec()).is_err());
}

fn markup() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        "[a-z あ-ん漢字「」\\[\\]/_0-9]{0,8}".prop_map(|s: String| s),
        Just("<br/>".into()),
        Just("<img src=\"a&amp;b\"/>".into()),
        Just("&amp;".into()),
        Just("&nbsp;".into()),
        Just("[[TAG_01]]".into()),
        Just("[[/TAG_02]]".into()),
        Just("<!-- c -->".into()),
        Just("\n  ".into()),
    ];
    leaf.prop_recursive(5, 60, 6, |inner| {
        (prop::sample::select(vec!["p", "div", "em", "span", "a", "li", "b"]), prop::collection::vec(inner, 0..6))
            .prop_map(|(n, k)| format!("<{n}>{}</{n}>", k.concat()))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// Any well-formed document: spans never overlap, tokens always restore, and
    /// putting the restored text back yields the same blocks again.
    #[test]
    fn blocks_survive_a_round_trip(body in markup()) {
        let src = format!("<body>{body}</body>");
        let blocks = find_blocks(&src).unwrap();
        let mut edits = Vec::new();
        for b in &blocks {
            prop_assert!(validate(&b.source_text, &b.source_text).is_empty(), "{:?}", b);
            edits.push((b.span.clone(), restore(&b.source_text, &b.token_map, &b.source_text).unwrap()));
        }
        let out = splice(&src, edits).unwrap();
        let again = find_blocks(&out).unwrap();
        prop_assert_eq!(blocks.iter().map(|b| &b.source_text).collect::<Vec<_>>(), again.iter().map(|b| &b.source_text).collect::<Vec<_>>());
    }

    #[test]
    fn arbitrary_input_never_panics(s in "\\PC{0,80}") {
        let _ = find_blocks(&s);
        let _ = pieces(&s);
    }
}
