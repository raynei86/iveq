//! Pages of a novel that are not its story: title pages, contents, copyright notices,
//! credits and author bios. Losing a page of story is worse than translating a
//! notice, so a page is only marked when its name or wording is clear.

use crate::book::Chapter;
use iveq_types::{LeftOut, plain_text};
use regex::Regex;
use std::{collections::BTreeMap, sync::LazyLock};

/// The longest notice or credits page in real books has about 850 characters.
const LONGEST: usize = 1500;
const LONGEST_BIO: usize = 400;
const LONGEST_TITLE_PAGE: usize = 120;
const LONGEST_CREDIT: usize = 60;
/// A shorter book title is too likely to be an ordinary word.
const TELLING_TITLE: usize = 4;

/// Pages that belong to the story or that readers like, whatever else is on them.
const KEPT: &[&str] = &[
    "あとがき",
    "後書き",
    "まえがき",
    "後記",
    "后记",
    "前言",
    "序",
    "序言",
    "序章",
    "プロローグ",
    "楔子",
    "解説",
    "あらすじ",
    "简介",
    "簡介",
    "内容简介",
    "內容簡介",
    "후기",
    "작가의말",
    "줄거리",
    "프롤로그",
];
const CONTENTS: &[&str] = &["目次", "目录", "目錄", "contents", "tableofcontents", "차례", "목차"];
const COPYRIGHT: &[&str] = &[
    "奥付",
    "初出",
    "初出一覧",
    "版权信息",
    "版權信息",
    "版权页",
    "版權頁",
    "版权声明",
    "版權聲明",
    "copyright",
    "colophon",
    "판권",
];
const CREDITS: &[&str] = &[
    "制作信息",
    "製作信息",
    "转载信息",
    "轉載信息",
    "录入信息",
    "錄入信息",
    "翻译信息",
    "翻譯信息",
    "制作者",
    "製作者",
];
const AUTHOR: &[&str] = &[
    "作者介绍",
    "作者介紹",
    "作者简介",
    "作者簡介",
    "著者紹介",
    "著者略歴",
    "著者プロフィール",
    "저자소개",
    "작가소개",
];

const NAMES: &[(&[&str], LeftOut)] = &[
    (CONTENTS, LeftOut::Contents),
    (COPYRIGHT, LeftOut::Copyright),
    (CREDITS, LeftOut::Credits),
    (AUTHOR, LeftOut::Author),
];

static NOTICE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"無断(で)?(複製|複写)|無断転載|著作権(法|および|及び)|(©|\(c\))\d{4}|サムネイルなどのイメージ画像|isbn[:-]?\d|allrightsreserved|版[权權]所有|未[经經][许許]可|未[经經]授[权權]|저작권법|무단(전재|복제)",
    )
    .unwrap()
});
static ROLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(作者|原作|著者|插[画畫图圖]|[译譯]者|翻[译譯]|[图圖]源|[扫掃][图圖]|[录錄]入|校[对對]|修图|制作|製作|イラスト|装[丁幀]|編集|지은이|옮긴이|일러스트)[:/]",
    )
    .unwrap()
});
static ART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"イラスト|デザイン|装[丁幀]|illustration|design").unwrap());

/// Books differ in spacing, width and case without meaning anything by it.
fn squeeze(text: &str) -> String {
    let narrow = |c: char| match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        c => c,
    };
    text.chars().filter(|c| !c.is_whitespace()).map(narrow).flat_map(char::to_lowercase).collect()
}

fn ends_a_sentence(line: &str) -> bool {
    let mut end = line.chars().rev();
    match end.next() {
        // After a Latin letter it can be an abbreviation.
        Some('.') => end.next().is_some_and(|c| !c.is_ascii()),
        c => c.is_some_and(|c| "。!?…".contains(c)),
    }
}

/// `label` is the page's line in the contents.
fn kind(lines: &[String], label: Option<&str>, title: &str, creators: &[String]) -> Option<LeftOut> {
    let first = lines.first()?;
    let length: usize = lines.iter().map(|l| l.chars().count()).sum();
    if length > LONGEST {
        return None;
    }
    let names = |name: &str| NAMES.iter().find(|(names, _)| names.contains(&name)).map(|(_, kind)| *kind);
    // Under such a name, quotation marks hold titles.
    if let Some(kind) = names(first) {
        return Some(kind);
    }
    let label = label.map(squeeze).filter(|l| !l.is_empty());
    let kept = |l: &String| KEPT.contains(&l.as_str());
    if kept(first) || label.as_ref().is_some_and(kept) || lines.iter().any(|l| l.starts_with(['「', '『', '“'])) {
        return None;
    }
    if let Some(kind) = label.as_deref().and_then(names) {
        return Some(kind);
    }
    let whole = lines.concat();
    if NOTICE.is_match(&whole) {
        return Some(LeftOut::Copyright);
    }
    let starts_with_author = !ends_a_sentence(first) && creators.iter().any(|c| first.starts_with(c));
    // The title itself can end like a sentence.
    if !lines.iter().any(|l| ends_a_sentence(l) && !title.contains(l.as_str())) {
        if lines.iter().any(|l| CONTENTS.contains(&l.as_str())) {
            return Some(LeftOut::Contents);
        }
        let titled = title.chars().count() >= TELLING_TITLE && whole.contains(title)
            || title.starts_with(first) && first.chars().count() >= TELLING_TITLE;
        if length <= LONGEST_CREDIT && label.is_none() && !titled && ART.is_match(&whole) {
            return Some(LeftOut::Credits);
        }
        let named = titled || creators.iter().any(|c| whole.contains(c));
        if length <= LONGEST_TITLE_PAGE && named && !lines.iter().any(kept) {
            return Some(if starts_with_author && !titled { LeftOut::Author } else { LeftOut::TitlePage });
        }
        if lines.iter().filter(|l| ROLE.is_match(l)).count() >= 2 {
            return Some(LeftOut::Credits);
        }
    }
    (length <= LONGEST_BIO && starts_with_author).then_some(LeftOut::Author)
}

/// Marks the pages of a book. The first chapter holds its title and contents labels, not
/// a page. `labels` gives the line in the contents that leads to a page.
pub(crate) fn mark(chapters: &mut [Chapter], title: &str, creators: &[String], labels: &BTreeMap<String, String>) {
    let title = squeeze(title);
    let creators: Vec<String> = creators.iter().map(|c| squeeze(c)).filter(|c| c.chars().count() > 1).collect();
    for c in chapters.iter_mut().skip(1) {
        let lines: Vec<String> =
            c.paragraphs.iter().map(|p| squeeze(&plain_text(&p.block.source_text))).filter(|l| !l.is_empty()).collect();
        let label = c.paragraphs.first().and_then(|p| labels.get(&p.doc_path));
        c.left_out = kind(&lines, label.map(String::as_str), &title, &creators);
    }
    keep_something(chapters);
}

/// A book of nothing but such pages is something else, so all of it is kept.
pub(crate) fn keep_something(chapters: &mut [Chapter]) {
    if chapters.iter().skip(1).all(|c| c.left_out.is_some()) {
        chapters.iter_mut().for_each(|c| c.left_out = None);
    }
}
