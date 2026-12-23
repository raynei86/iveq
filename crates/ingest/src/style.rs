//! What the book's own stylesheets say, and the one that is added to them.

use iveq_types::TargetLang;
use regex::Regex;
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// Classes of the original book that matter for its new layout.
#[derive(Default)]
pub struct Classes {
    /// Dots beside each character, the Japanese way to stress a word.
    pub emphasis: BTreeSet<String>,
    /// Text set to the right or in the middle.
    pub aligned: BTreeSet<String>,
    /// Books by the Japanese publishers' guide carry a horizontal style of their own.
    pub horizontal: bool,
}

impl Classes {
    pub fn read(&mut self, css: &str) {
        static RULE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([^{}]*)\{([^{}]*)\}").unwrap());
        static NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)/\*.*?\*/").unwrap());
        // Rules for one place, as in `.p-titlepage .main`, say nothing about the class.
        static NAME: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^\s*(?:\.(?:vrtl|hltr)\s+)?\w*\.([\w-]+)\s*$").unwrap());
        static DOTS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"text-emphasis(?:-style)?\s*:\s*([\w-]+)").unwrap());
        static ALIGN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"text-align\s*:\s*(?:center|right|end)").unwrap());
        let css = NOTE.replace_all(css, "");
        for rule in RULE.captures_iter(&css) {
            let dots = DOTS.captures_iter(&rule[2]).any(|d| &d[1] != "none");
            let aligned = ALIGN.is_match(&rule[2]);
            for selector in rule[1].split(',') {
                self.horizontal |= selector.trim() == ".hltr" || selector.contains(".hltr ");
                let Some(name) = NAME.captures(selector) else { continue };
                if dots {
                    self.emphasis.insert(name[1].to_string());
                }
                if aligned {
                    self.aligned.insert(name[1].to_string());
                }
            }
        }
    }
}

pub fn has_class(list: &str, wanted: &BTreeSet<String>) -> bool {
    list.split_whitespace().any(|c| wanted.contains(c))
}

// EPUBCheck rejects the `direction` property, so it must not be added here.
const SHARED: &str = r#"html, body, body * {
  writing-mode: horizontal-tb !important;
  -webkit-writing-mode: horizontal-tb !important;
  -epub-writing-mode: horizontal-tb !important;
  text-orientation: mixed !important;
}
/* Class names are doubled to come before those of the original book. */
.iveq-p.iveq-p { margin-top: 0; margin-bottom: 0; }
.iveq-in.iveq-in { margin-left: 2em; text-indent: 0; }
.iveq-h.iveq-h {
  margin: 2em 0 1.5em;
  text-align: center;
  text-indent: 0;
  -webkit-hyphens: none;
  hyphens: none;
  page-break-after: avoid;
  break-after: avoid;
  page-break-inside: avoid;
  break-inside: avoid;
}
.iveq-new.iveq-new { font-weight: bold; line-height: 1.3; }
h1.iveq-new { font-size: 1.6em; }
h2.iveq-new { font-size: 1.4em; }
h3.iveq-new { font-size: 1.15em; }
.iveq-break.iveq-break { border: 0; height: 0; margin: 1.6em auto; }
.iveq-line.iveq-line { border-top: 1px solid; width: 20%; }
.iveq-mark.iveq-mark { margin: 1.5em 0; text-align: center; text-indent: 0; }
.iveq-pic.iveq-pic {
  margin: 0;
  text-align: center;
  text-indent: 0;
  page-break-inside: avoid;
  break-inside: avoid;
}
.iveq-pic img { max-width: 100%; max-height: 100%; }
.iveq-pic + .iveq-pic { page-break-before: always; break-before: page; }
body.iveq-page.iveq-page { width: auto; }
body.iveq-page nav ol { list-style-type: none; padding-left: 1em; }
.iveq-ref.iveq-ref {
  font-size: .7em;
  font-style: normal;
  font-weight: normal;
  line-height: 0;
  vertical-align: super;
  -webkit-text-emphasis: none;
  text-emphasis: none;
}
.iveq-ref a { text-decoration: none; }
.iveq-note.iveq-note { margin: 0 0 .8em; text-indent: 0; }
.iveq-note p { margin: 0; text-indent: 0; }
.iveq-anchor.iveq-anchor { height: 0; margin: 0; overflow: hidden; }
"#;

const ENGLISH: &str = r#"body.iveq-page.iveq-page { font-family: serif; word-break: normal; }
body.iveq-page * { word-break: normal !important; }
.iveq-p.iveq-p { font-family: inherit; text-indent: 1em; -webkit-hyphens: auto; hyphens: auto; }
.iveq-p.iveq-first { text-indent: 0; }
.iveq-em.iveq-em {
  font-style: italic;
  -webkit-text-emphasis: none !important;
  -epub-text-emphasis: none !important;
  text-emphasis: none !important;
}
"#;

/// Fonts of a Japanese book may lack simplified characters.
const CHINESE: &str = r#"html, body, body * {
  font-family: "Songti SC", "Noto Serif CJK SC", "Source Han Serif SC", SimSun, serif !important;
}
.iveq-p.iveq-p { text-indent: 2em; }
"#;

pub fn stylesheet(lang: TargetLang) -> String {
    match lang {
        TargetLang::En => format!("{SHARED}{ENGLISH}"),
        TargetLang::ZhHans => format!("{SHARED}{CHINESE}"),
    }
}
