//! "Rename everywhere": exact, reversible, and never inside formatting tokens.

use iveq_store::{Store, StoreError, repo};
use iveq_types::{Piece, RenameMatch, pieces};

pub struct Plan {
    pub matches: Vec<RenameMatch>,
    /// Paragraphs a person edited; these are left alone.
    pub locked_skipped: u32,
    changes: Vec<(String, u32, String)>,
}

pub fn preview(store: &Store, from: &str, to: &str) -> Result<Plan, StoreError> {
    let mut plan = Plan { matches: vec![], locked_skipped: 0, changes: vec![] };
    for p in store.read(repo::all_paragraphs)? {
        let Some(before) = p.translated else { continue };
        let after = replace(&before, from, to);
        if after == before {
            continue;
        }
        if p.human_edited {
            plan.locked_skipped += 1;
            continue;
        }
        plan.matches.push(RenameMatch { paragraph_id: p.id.clone(), before, after: after.clone() });
        plan.changes.push((p.id, p.revision, after));
    }
    Ok(plan)
}

/// Returns the ID that undoes this rename.
pub async fn apply(store: &Store, plan: Plan) -> Result<String, StoreError> {
    let batch = crate::engine::new_id("ren");
    let id = batch.clone();
    store.write(move |tx| repo::apply_rename(tx, &id, &plan.changes)).await?;
    Ok(batch)
}

pub async fn undo(store: &Store, batch: String) -> Result<usize, StoreError> {
    store.write(move |tx| repo::undo_rename(tx, &batch)).await
}

fn replace(text: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for piece in pieces(text) {
        let Piece::Text(t) = piece else { continue };
        let start = t.as_ptr() as usize - text.as_ptr() as usize;
        out.push_str(&text[at..start]);
        at = start + t.len();
        let mut done = 0;
        for (i, _) in t.match_indices(from) {
            let whole = !t[..i].chars().next_back().is_some_and(char::is_alphanumeric)
                && !t[i + from.len()..].chars().next().is_some_and(char::is_alphanumeric);
            if whole {
                out.push_str(&t[done..i]);
                out.push_str(to);
                done = i + from.len();
            }
        }
        out.push_str(&t[done..]);
    }
    out + &text[at..]
}

#[cfg(test)]
mod tests {
    use super::replace;

    #[test]
    fn whole_words_only_and_tokens_untouched() {
        let r = |t| replace(t, "Kuro", "Black");
        assert_eq!(r("Kuro's cat, Kuro-san and Kurosaki."), "Black's cat, Black-san and Kurosaki.");
        assert_eq!(r("[[TAG_01]]Kuro[[/TAG_01]] ran[[TAG_02/]]"), "[[TAG_01]]Black[[/TAG_01]] ran[[TAG_02/]]");
        assert_eq!(replace("[[TAG_01]]TAG[[/TAG_01]]", "TAG", "X"), "[[TAG_01]]X[[/TAG_01]]");
    }
}
