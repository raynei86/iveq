//! Earlier volumes of a series, as the window sees them.

use crate::{
    App, Fail, Open,
    books::{blocking, read_book},
};
use iveq_ingest::book::TextRules;
use iveq_pipeline::series::{self as reading, Unfit};
use iveq_store::{
    editor, repo,
    series::{self, Volume},
};
use iveq_types::*;
use std::{cmp::Ordering, path::Path};

/// Longest name a person can enter, as in the glossary.
const MAX_NAME: usize = 500;
const EXAMPLE_CHARS: usize = 160;

impl App {
    /// The volumes cannot change while a run is reading them.
    fn idle_book(&self) -> Result<std::sync::Arc<Open>, Fail> {
        let book = self.current()?;
        if self.is_running(&book.id) {
            return Err(Fail::new(ErrorCode::JobActive, "Pause the translation first."));
        }
        Ok(book)
    }

    pub(crate) fn series_get(&self) -> Result<SeriesView, Fail> {
        let store = &self.current()?.store;
        let into = store.read(repo::book)?.target_lang;
        let (volumes, matches, lore, recap, rows) = store.read(|db| {
            Ok((
                series::volumes(db)?,
                series::matches(db)?,
                repo::lore(db)?,
                series::recap(db)?,
                repo::all_paragraphs(db)?,
            ))
        })?;
        let volumes = (volumes.into_iter())
            .map(|v| SeriesVolume { length: v.parts.iter().map(|p| length(p, into)).sum(), title: v.title })
            .collect();
        let mut names: Vec<SeriesName> = (matches.into_iter())
            .filter_map(|m| {
                let l = lore.iter().find(|l| l.id == m.entry_id && l.status == LoreStatus::PendingReview)?;
                let place = rows.iter().find(|p| Some(&p.id) == l.evidence_paragraph_id.as_ref());
                Some(SeriesName {
                    entry_id: m.entry_id,
                    source_term: l.source_term.clone(),
                    name: l.target_term.clone().unwrap_or_default(),
                    kind: l.entry_type,
                    about: l.notes.clone(),
                    sure: m.sure,
                    options: m.options,
                    example: place.map(|p| sentence(&plain_text(&p.source_text), &l.source_term)),
                })
            })
            .collect();
        // Doubtful ones first, then those with a choice, then the most common.
        names.sort_by_key(|n| {
            let uses = n.options.iter().map(|o| o.uses).max().unwrap_or(0);
            (n.sure, n.options.len() < 2, n.kind != LoreType::Character, std::cmp::Reverse(uses))
        });
        Ok(SeriesView { volumes, names, recap })
    }

    /// Lets the person choose files and puts them after the volumes already there.
    pub(crate) async fn series_add(&self) -> Result<Option<SeriesView>, Fail> {
        let into = self.idle_book()?.store.read(repo::book)?.target_lang;
        let mut paths = self.s.host.pick_volumes().await;
        if paths.is_empty() {
            return Ok(None);
        }
        paths.sort_by(|a, b| by_number(&stem(a), &stem(b)));
        let new = blocking(move || paths.iter().map(|p| read_volume(p, into)).collect::<Result<Vec<_>, _>>()).await?;
        // Looked up again: the dialog may have been open for a while.
        let book = self.idle_book()?;
        let mut all = book.store.read(series::volumes)?;
        all.extend(new);
        reading::set_volumes(&book.store, all).await?;
        self.series_get().map(Some)
    }

    /// Keeps only these volumes, in this order. They are counted from 1.
    pub(crate) async fn series_arrange(&self, keep: Vec<u32>) -> Result<SeriesView, Fail> {
        let book = self.idle_book()?;
        let mut all: Vec<Option<Volume>> = book.store.read(series::volumes)?.into_iter().map(Some).collect();
        let chosen: Option<Vec<Volume>> =
            (keep.iter()).map(|n| all.get_mut((*n as usize).checked_sub(1)?).and_then(Option::take)).collect();
        let chosen = chosen.ok_or_else(|| Fail::new(ErrorCode::InvalidInput, "These volumes have changed."))?;
        reading::set_volumes(&book.store, chosen).await?;
        self.series_get()
    }

    /// What a person decided about the names that were found. All or nothing.
    pub(crate) async fn series_decide(&self, decisions: Vec<SeriesDecision>) -> Result<(), Fail> {
        for d in &decisions {
            let ok = d.name.as_ref().is_none_or(|e| !e.trim().is_empty() && e.chars().count() <= MAX_NAME);
            if !ok {
                return Err(Fail::new(ErrorCode::InvalidInput, "Every name needs a translation."));
            }
        }
        let book = self.current()?;
        let changed = book.store.write(move |tx| {
            let lore = repo::lore(tx)?;
            let waiting = |id: &str| lore.iter().any(|l| l.id == id && l.status == LoreStatus::PendingReview);
            if !decisions.iter().all(|d| waiting(&d.entry_id)) {
                return Ok(false);
            }
            for d in &decisions {
                match &d.name {
                    Some(name) => {
                        repo::set_target(tx, &d.entry_id, name.trim())?;
                        repo::review_lore(tx, &d.entry_id, true)?;
                    }
                    // Not the same name. Without an entry, it is collected like any new one.
                    None => editor::delete_lore(tx, &d.entry_id)?,
                }
            }
            Ok(true)
        });
        if !changed.await? {
            return Err(Fail::new(ErrorCode::RevisionConflict, "These names were already reviewed."));
        }
        self.lore_touched(&book)
    }
}

fn stem(p: &Path) -> String {
    p.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Words, or characters in a text without spaces.
fn length(text: &str, into: TargetLang) -> u32 {
    let n = match into {
        TargetLang::En => text.split_whitespace().count(),
        TargetLang::ZhHans => text.chars().filter(|c| !c.is_whitespace()).count(),
    };
    n as u32
}

fn read_volume(path: &Path, into: TargetLang) -> Result<Volume, Fail> {
    let bad = |why: &str| Fail::new(ErrorCode::UnsupportedFile, format!("\"{}\" {why}", stem(path)));
    let mut book = read_book(path, &TextRules::default())
        .map_err(|e| if e.0.code == ErrorCode::UnsupportedFile { bad("could not be read.") } else { e })?;
    if book.title.trim().is_empty() {
        book.title = stem(path);
    }
    reading::volume(&book, into).map_err(|e| match (e, into) {
        (Unfit::OtherLanguage, TargetLang::En) => {
            bad("is not in English. Choose the English translation of the earlier volume.")
        }
        (Unfit::OtherLanguage, TargetLang::ZhHans) => {
            bad("is not in Chinese. Choose the Simplified Chinese translation of the earlier volume.")
        }
        (Unfit::Traditional, _) => bad("is in Traditional Chinese. This book needs a volume in Simplified Chinese."),
        (Unfit::Short, _) => bad("has hardly any text."),
    })
}

/// "Volume 10" comes after "Volume 9".
fn by_number(a: &str, b: &str) -> Ordering {
    // Numbers are padded, so that comparing text also compares them.
    let key = |s: &str| -> String {
        let lower = s.to_lowercase();
        let (mut out, mut rest) = (String::new(), lower.as_str());
        while let Some(c) = rest.chars().next() {
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let n = if digits > 0 { digits } else { c.len_utf8() };
            out += &if digits > 0 { format!("{:0>12}", &rest[..n]) } else { rest[..n].to_string() };
            rest = &rest[n..];
        }
        out
    };
    key(a).cmp(&key(b))
}

/// The sentence around a name, for judging what it means.
fn sentence(text: &str, term: &str) -> String {
    let found = text.split_inclusive(['。', '！', '？', '.', '!', '?']).find(|s| s.contains(term)).unwrap_or(text);
    found.trim().chars().take(EXAMPLE_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumes_sort_by_number() {
        let mut v = ["Vol 10", "vol 9 b", "Vol 1", "Vol 9 a", "Extra"];
        v.sort_by(|a, b| by_number(a, b));
        assert_eq!(v, ["Extra", "Vol 1", "Vol 9 a", "vol 9 b", "Vol 10"]);
    }
}
