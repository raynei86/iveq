//! Everything that crosses the IPC boundary. TypeScript versions are generated
//! into `ui/src/bindings` by `cargo test -p iveq-types`.

use crate::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

macro_rules! dto {
    ($($(#[$m:meta])* $name:ident { $($(#[$f:meta])* $field:ident : $ty:ty),* $(,)? })+) => {$(
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
        #[serde(rename_all = "camelCase")]
        #[ts(export)]
        pub struct $name { $($(#[$f])* pub $field: $ty),* }
    )+};
}

dto! {
    AppError { code: ErrorCode, message: String, retryable: bool, details: Option<serde_json::Value> }

    // Library and ingest
    // With a `problem`, languages and progress are not known. `backup_from` is the time of
    // the copy iveq kept before an upgrade, given when the book can be restored.
    ProjectCard { id: String, title: String, source_lang: SourceLang, target_lang: TargetLang, done_chunks: u32, total_chunks: u32, last_opened_at: Option<String>, reading: Option<String>, problem: Option<ShelfProblem>, backup_from: Option<String>, job: Option<JobView> }
    ProjectOverview { id: String, title: String, source_lang: SourceLang, target_lang: TargetLang, source_format: SourceFormat, view: ViewMode, chapters: Vec<ChapterNode>, open_questions: u32, pending_lore: u32, resumable_job: Option<JobView>, #[ts(type = "number")] spent_micros: i64, #[ts(type = "number | null")] spending_limit_micros: Option<i64>, failed_chunks: u32, stale_chunks: u32, whole_book: bool, wait_for_off_peak: bool, translate_through: Option<u32>, place: Option<String> }
    ChapterNode { id: String, ordinal: u32, title: Option<String>, translated_title: Option<String>, left_out: Option<LeftOut>, chunks: Vec<ChunkNode> }
    ChunkNode { id: String, ordinal: u32, status: ChunkStatus, critic_state: CriticState, open_issues: u32, stale: bool, clean: bool }
    IngestPreview { preview_id: String, title: String, format: SourceFormat, guessed_lang: Option<SourceLang>, encoding: String, chapters: Vec<DetectedChapter>, warnings: Vec<String> }
    // `opening` is the first words, for pages without a title. `left_out` says why iveq
    // would not translate the page.
    DetectedChapter { title: Option<String>, opening: String, paragraphs: u32, characters: u32, left_out: Option<LeftOut> }
    IngestOptions { title: String, source_lang: SourceLang, target_lang: TargetLang, chapter_rules: ChapterRules }
    // Heading pattern applies to TXT imports only.
    ChapterRules { heading_pattern: Option<String>, blank_line_paragraphs: Option<bool>, excluded_chapters: Vec<u32> }

    // New chapters for a book on the shelf. `index` counts from 1 in the file.
    AddPreview { preview_id: String, last_chapter: Option<String>, chapters: Vec<AddedChapter>, warnings: Vec<String> }
    AddedChapter { index: u32, title: Option<String>, opening: String, characters: u32, left_out: Option<LeftOut>, state: AddedState }
    // Either `same` paragraphs without a change, or one paragraph as it was and as it is now.
    DiffRow { same: u32, old: Option<Vec<DiffPiece>>, new: Option<Vec<DiffPiece>> }
    DiffPiece { text: String, changed: bool }

    // A question about a passage and its answer. `marked` is the wording it was about and
    // `suggestion` a full new version. `current` is false once the text is a different one.
    PassageQuestion { id: u32, paragraph_id: String, marked: Option<String>, question: String, answer: String, suggestion: Option<String>, current: bool }

    // A second reading above `words` of a translation. `placed` is false once those words are gone.
    Reading { id: u32, words: String, reading: String, placed: bool }

    // A note for the reader of the book. `placed` is false once its words are gone.
    TranslatorNote { id: u32, words: String, body: String, placed: bool }

    // Where a text appears in the book. `total` also counts hits that are not listed.
    TextHits { hits: Vec<TextHit>, total: u32 }
    TextHit { paragraph_id: String, source: Vec<FoundPiece>, translation: Option<Vec<FoundPiece>> }
    FoundPiece { text: String, found: bool }

    // Providers
    ProviderConfig { id: String, name: String, kind: ProviderKind, base_url: String, has_key: bool, max_concurrency: u32 }
    ProviderTest { ok: bool, latency_ms: u32, structured_output: Option<StructuredOutput>, context_tokens: Option<u32>, error: Option<AppError> }
    // Prices are USD per million tokens. `peak_factor` covers time-of-day pricing.
    ModelInfo { id: String, name: String, input_price: Option<f64>, cached_price: Option<f64>, output_price: Option<f64>, peak_factor: Option<f64>, context_tokens: Option<u32>, usable: bool, unusable_reason: Option<String>, recommended: bool }
    StageSettings { stage: Stage, provider_id: String, model: String, temperature: Option<f32>, thinking: bool }
    // `high_micros` includes busy hours, when the price is `peak_factor` times higher.
    // `can_wait` says that iveq knows these hours.
    CostEstimate { #[ts(type = "number")] per_chapter_micros: i64, #[ts(type = "number")] low_micros: i64, #[ts(type = "number")] high_micros: i64, peak_factor: f64, can_wait: bool, assumptions: Vec<String> }

    // Context
    StyleBrief { point_of_view: Option<String>, tense: Option<String>, tone: String, honorifics: String, extra_rules: Vec<String>, examples: Vec<StyleExample>, #[serde(default)] voice: Option<String>, #[serde(default)] passages: Vec<String> }
    StyleExample { source: String, translation: String }
    LoreEntry { id: String, #[serde(rename = "type")] entry_type: LoreType, source_term: String, target_term: Option<String>, aliases: Vec<String>, pronouns: Option<String>, speech_style: Option<String>, notes: Option<String>, match_mode: MatchMode, status: LoreStatus, supersedes_id: Option<String>, origin: LoreOrigin, evidence_paragraph_id: Option<String>, revision: u32 }
    // How a name was matched to earlier volumes. `options` starts with the suggestion.
    SeriesMatch { entry_id: String, sure: bool, options: Vec<SeriesOption> }
    SeriesOption { #[serde(alias = "english")] name: String, volume: u32, uses: u32 }
    SeriesView { volumes: Vec<SeriesVolume>, names: Vec<SeriesName>, recap: Option<String> }
    // `length` counts words, or characters in Chinese.
    SeriesVolume { title: String, length: u32 }
    // A name still waiting for a decision.
    SeriesName { entry_id: String, source_term: String, name: String, kind: LoreType, about: Option<String>, sure: bool, options: Vec<SeriesOption>, example: Option<String> }
    // Without a `name`, it is not the same name.
    SeriesDecision { entry_id: String, name: Option<String> }
    LoreFilter { status: Option<LoreStatus>, entry_type: Option<LoreType>, query: Option<String>, page: u32 }
    LorePage { entries: Vec<LoreEntry>, total: u32 }
    LoreImportPreview { preview_id: String, entries: Vec<LoreEntry>, conflicts: u32, warnings: Vec<String> }
    SummaryView { chapter_id: String, chapter_digest: Option<String>, story_so_far: Option<String>, human_edited: bool }

    // Jobs
    // `whole_book` false stays a few chapters ahead of the reader. Null for this or
    // `wait_for_off_peak` keeps the choice made before.
    JobScope { chapter_ids: Vec<String>, chunk_ids: Vec<String>, only_paragraph_ids: Vec<String>, wait_for_off_peak: Option<bool>, #[ts(type = "number | null")] spending_limit_micros: Option<i64>, whole_book: Option<bool> }
    // `policy` is fixed when the job starts; switching views does not change it.
    // `waiting_until` is set while a running job waits for cheaper hours.
    JobView { id: String, kind: JobKind, state: JobState, policy: ViewMode, done: u32, total: u32, pause_reason: Option<PauseReason>, error_code: Option<ErrorCode>, waiting_until: Option<String> }

    // Editor view
    ChunkView { id: String, chapter_id: String, status: ChunkStatus, critic_state: CriticState, stale_reason: Option<String>, last_error: Option<ErrorCode>, paragraphs: Vec<ParagraphView> }
    ParagraphView { id: String, kind: ParagraphKind, source_text: String, translated_text: Option<String>, tokens: Vec<TokenBadge>, human_edited: bool, revision: u32, issues: Vec<QaIssue>, comments: Vec<ReviewComment>, questions: Vec<PassageQuestion>, bookmarked: bool, repeats: Vec<Repeat>, readings: Vec<Reading>, notes: Vec<TranslatorNote> }
    // A line that `others` more passages have. `differs`: at least one translates it differently.
    Repeat { line: String, others: u32, differs: bool }
    Bookmark { paragraph_id: String, source: String, translation: Option<String> }
    // Characters of the visible translation, counted without formatting, in this version of it.
    MarkedWords { start: u32, end: u32, revision: u32 }
    // A proposal. It is saved like an edit, and only if the passage still has this revision.
    NewText { paragraph_id: String, revision: u32, text: String }
    TokenBadge { token: String, label: String, paired: bool }
    QaIssue { id: u32, paragraph_id: Option<String>, category: String, severity: Severity, explanation: String, suggested_revision: Option<String>, can_accept: bool, resolution: IssueResolution }
    ReviewComment { id: u32, paragraph_id: String, category: NoteCategory, body: String, state: CommentState }
    ParagraphVersion { id: u32, text: String, origin: TextOrigin, created_at: String }

    // Models that run on this computer
    LocalState { supported: bool, hardware: Option<LocalHardware>, models: Vec<LocalModel>, recommended: Option<String>, active: Option<String>, setup: Option<LocalSetup> }
    LocalHardware { gpu: Option<String>, gpu_gb: f64, gpu_shared: bool, memory_gb: f64, free_disk_gb: f64 }
    // `own` is a file the user chose; it is used where it is.
    LocalModel { id: String, name: String, about: String, size_gb: f64, fits: Option<bool>, downloaded: bool, own: bool }
    LocalSetup { model_id: String, step: LocalStep, done: f64, total: f64, novel_hours: Option<f64>, error: Option<AppError> }

    // Reader view
    ReaderChapter { id: String, title: String, left_out: Option<LeftOut>, paragraphs: Vec<ReaderParagraph>, previous_id: Option<String>, next_id: Option<String> }
    // `after` is the paragraph it follows; without one it comes before the text.
    ReaderPicture { file: String, after: Option<String>, width: u32, height: u32 }
    // `parts` is the same text cut where readings and footnotes stand; empty without any.
    ReaderParagraph { id: String, kind: ParagraphKind, text: Option<String>, parts: Vec<ReaderPart>, source: String, uncertain: bool, locked: bool }
    // `note` follows the text of its part.
    ReaderPart { text: String, reading: Option<String>, note: Option<ReaderFootnote> }
    // Numbered within the chapter. The saved book counts through all of its pages.
    ReaderFootnote { number: u32, words: String, body: String }
    ReaderQuestion { id: u32, chapter_id: String, kind: QuestionKind, term: String, source_term: String, prompt: String, example: Option<String>, options: Vec<String>, best_guess: String, state: QuestionState, answer: Option<String> }
    UncertainPassage { paragraph_id: String, chapter_id: String, text: String, reason: String }
    // A name that appears in the passage a reader is unhappy with.
    NameChoice { entry_id: String, current: String, source: String }
    RenamePreview { preview_id: String, from: String, to: String, matches: Vec<RenameMatch>, locked_skipped: u32 }
    RenameMatch { paragraph_id: String, before: String, after: String }

    // Export and app
    ExportCheck { blockers: Vec<ExportProblem>, warnings: Vec<ExportProblem>, uncertain: u32, readings: u32 }
    ExportProblem { chunk_id: Option<String>, message: String, allows_draft: bool }
    ExportOptions { allow_draft: bool, accept_as_reader: bool, layout_override: bool, chinese_quotes: Option<ChineseQuotes> }
    UpdateInfo { version: String, can_install: bool }
    About { version: String, system: String }
    Snapshot { seq: u32, open_project: Option<ProjectOverview>, jobs: Vec<JobView>, running_project: Option<String>, update: Option<UpdateInfo>, waiting_file: Option<WaitingFile> }
    /// A file dropped on the window or opened with iveq. One with a problem cannot be opened.
    WaitingFile { name: String, problem: Option<String> }
    EventEnvelope { seq: u32, project_id: Option<String>, event: AppEvent }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PauseReason {
    User,
    /// Names matched to earlier volumes wait for a person.
    SeriesReview,
    QuestionsAfterChapterOne,
    TermReviewAfterChapterOne,
    /// Far enough ahead of the person reading; opening a later chapter goes on.
    ReadAhead,
    KeyProblem,
    ProviderUnreachable,
    NoCredit,
    SpendingLimit,
    RepeatedFailures,
    Storage,
}

/// How a chapter in a file relates to the book.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AddedState {
    New,
    Same,
    Changed,
    /// Between chapters the book has, but not one of them.
    Unplaced,
}

/// What became of a file that was dropped on the window or opened with iveq.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum OpenedFile {
    /// Not on the shelf until the person confirms the import.
    Novel { preview: IngestPreview },
    /// A copy of an iveq book, now on the shelf.
    Book { id: String },
}

/// What the app will do about a "Something's off" note.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "fix", rename_all = "snake_case", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum NoteOutcome {
    /// The reader picks which name and how it should be written.
    Rename { candidates: Vec<NameChoice> },
    /// Already done. `previous_version` restores the old text.
    Retranslated { paragraph: ReaderParagraph, changed: bool, previous_version: Option<u32> },
    /// The paragraph is locked by a human edit; ask before replacing it.
    NeedsUnlock { paragraph_id: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum AppEvent {
    #[serde(rename = "job.state")]
    JobState { job: JobView },
    #[serde(rename = "job.progress")]
    JobProgress { job_id: String, done: u32, total: u32, current_chunk_id: Option<String> },
    /// Earlier volumes are being read, before any chapter is translated.
    #[serde(rename = "series.progress")]
    SeriesProgress { done: u32, total: u32 },
    #[serde(rename = "job.backoff")]
    JobBackoff { job_id: String, provider_id: String, resume_at: String, reason: ErrorCode },
    #[serde(rename = "job.usage")]
    JobUsage {
        job_id: String,
        #[ts(type = "number")]
        input_tokens: u64,
        #[ts(type = "number")]
        cached_tokens: u64,
        #[ts(type = "number")]
        output_tokens: u64,
        #[ts(type = "number")]
        cost_micros: i64,
        estimated: bool,
    },
    #[serde(rename = "chunk.changed")]
    ChunkChanged { chunk_id: String, status: ChunkStatus, critic_state: CriticState, open_issues: u32 },
    #[serde(rename = "paragraph.changed")]
    ParagraphChanged { paragraph_id: String, revision: u32 },
    #[serde(rename = "questions.changed")]
    QuestionsChanged { open_count: u32 },
    #[serde(rename = "lore.changed")]
    LoreChanged { pending_count: u32 },
    #[serde(rename = "summary.changed")]
    SummaryChanged { chapter_id: String },
    #[serde(rename = "local.changed")]
    LocalChanged { setup: LocalSetup },
    /// The window should ask whether to stop the run and close.
    #[serde(rename = "app.close_asked")]
    CloseAsked,
    #[serde(rename = "app.file_waiting")]
    FileWaiting { file: WaitingFile },
    /// Files are being dragged over the window, or no longer.
    #[serde(rename = "app.file_over")]
    FileOver { over: bool },
    #[serde(rename = "update.available")]
    UpdateAvailable { update: UpdateInfo },
    #[serde(rename = "update.progress")]
    UpdateProgress { done: f64, total: Option<f64> },
    #[serde(rename = "update.installing")]
    UpdateInstalling,
}

/// Every IPC command. `ui/src/ipc/commands.ts` declares the argument and result
/// types; the test below keeps the two lists identical.
pub const COMMANDS: &[&str] = &[
    "library_list",
    "project_open",
    "project_close",
    "project_delete",
    "project_rename",
    "project_save_copy",
    "project_open_copy",
    "project_restore",
    "cover_get",
    "file_open",
    "file_decline",
    "ingest_pick_file",
    "ingest_commit",
    "provider_list",
    "provider_save",
    "provider_delete",
    "provider_set_key",
    "provider_delete_key",
    "provider_test",
    "provider_models",
    "local_state",
    "local_pick_file",
    "local_setup",
    "local_cancel",
    "local_remove",
    "stage_settings_get",
    "stage_settings_set",
    "cost_estimate",
    "lore_list",
    "lore_upsert",
    "lore_review",
    "lore_delete",
    "lore_impact",
    "lore_import",
    "lore_import_commit",
    "lore_export",
    "summary_get",
    "summary_set",
    "series_get",
    "series_add",
    "series_arrange",
    "series_decide",
    "job_start",
    "job_pause",
    "job_resume",
    "job_cancel",
    "reading_at",
    "chapters_pick",
    "chapters_diff",
    "chapters_add",
    "place_set",
    "chapter_pictures",
    "picture_get",
    "job_list",
    "chapter_tree",
    "chapter_view",
    "text_find",
    "passage_redo",
    "passage_ask",
    "passage_ask_stop",
    "passage_question_delete",
    "bookmark_set",
    "bookmark_list",
    "notes_translate",
    "tokens_validate",
    "paragraph_save",
    "paragraph_unlock",
    "paragraph_history",
    "paragraph_restore",
    "issue_accept",
    "issue_dismiss",
    "comment_add",
    "comment_update",
    "comment_delete",
    "reading_change",
    "reading_remove",
    "readings_add",
    "note_add",
    "note_change",
    "note_remove",
    "note_draft",
    "chunk_retry",
    "page_translate",
    "chunk_retry_stop",
    "chunk_approve",
    "chunk_unapprove",
    "chunk_approve_clean",
    "reader_chapter",
    "reader_note",
    "question_list",
    "question_answer",
    "question_dismiss",
    "rename_preview",
    "rename_apply",
    "rename_undo",
    "uncertain_list",
    "view_set",
    "export_check",
    "export_run",
    "update_check",
    "about",
    "log_read",
    "log_page",
    "update_install",
    "export_reveal",
    "link_open",
    "app_subscribe",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typescript_command_list_matches() {
        let ts = include_str!("../../../ui/src/ipc/commands.ts");
        let mut found: Vec<&str> =
            ts.lines().filter_map(|l| l.strip_prefix("  ")?.split_once(": { args:")).map(|(name, _)| name).collect();
        let mut want = COMMANDS.to_vec();
        found.sort_unstable();
        want.sort_unstable();
        assert_eq!(found, want);
    }

    #[test]
    fn events_have_the_documented_shape() {
        let e = EventEnvelope { seq: 1, project_id: None, event: AppEvent::QuestionsChanged { open_count: 2 } };
        let v = serde_json::to_value(e).unwrap();
        assert_eq!(v["event"], serde_json::json!({"type": "questions.changed", "openCount": 2}));
    }
}
