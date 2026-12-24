import type * as T from "../bindings";

/** Every backend command: `args` is sent, `result` comes back. Kept in step with
 *  COMMANDS in crates/types/src/dto.rs by a Rust test. */
export interface Commands {
  library_list: { args: {}; result: T.ProjectCard[] };
  project_open: { args: { projectId: string }; result: T.ProjectOverview };
  project_close: { args: {}; result: null };
  project_rename: { args: { projectId: string; title: string }; result: null };
  project_delete: { args: { projectId: string }; result: null };
  project_save_copy: { args: {}; result: string | null };
  project_open_copy: { args: {}; result: string | null };
  /** For a missing or damaged book. False if the person chose no file. */
  project_restore: { args: { projectId: string; fromBackup: boolean }; result: boolean };
  /** A small picture of the cover as a data URL. Made on first use, then kept. */
  cover_get: { args: { projectId: string }; result: string | null };
  /** The file that was dropped on the window or opened with iveq. */
  file_open: { args: {}; result: T.OpenedFile };
  file_decline: { args: {}; result: null };
  ingest_pick_file: { args: {}; result: T.IngestPreview | null };
  ingest_commit: { args: { previewId: string; options: T.IngestOptions }; result: string };

  provider_list: { args: {}; result: T.ProviderConfig[] };
  provider_save: { args: { config: T.ProviderConfig }; result: T.ProviderConfig };
  provider_delete: { args: { id: string }; result: null };
  provider_set_key: { args: { id: string; key: string; storage: T.KeyStorage }; result: null };
  provider_delete_key: { args: { id: string }; result: null };
  provider_test: { args: { id: string; model: string }; result: T.ProviderTest };
  provider_models: { args: { id: string }; result: T.ModelInfo[] };
  local_state: { args: { check: boolean }; result: T.LocalState };
  local_pick_file: { args: {}; result: T.LocalModel | null };
  local_setup: { args: { modelId: string }; result: null };
  local_cancel: { args: {}; result: null };
  local_remove: { args: { modelId: string }; result: null };
  stage_settings_get: { args: {}; result: T.StageSettings[] };
  stage_settings_set: { args: { settings: T.StageSettings }; result: null };
  cost_estimate: { args: {}; result: T.CostEstimate };

  lore_list: { args: { filter: T.LoreFilter }; result: T.LorePage };
  lore_upsert: { args: { entry: T.LoreEntry; expectedRevision: number }; result: T.LoreEntry };
  lore_review: { args: { ids: string[]; decision: "approve" | "reject" }; result: null };
  lore_delete: { args: { id: string }; result: null };
  lore_impact: { args: { id: string }; result: string[] };
  lore_import: { args: {}; result: T.LoreImportPreview | null };
  lore_import_commit: { args: { previewId: string; approveAll: boolean }; result: number };
  lore_export: { args: {}; result: string | null };
  summary_get: { args: { chapterId: string }; result: T.SummaryView };
  summary_set: { args: { chapterId: string; kind: T.SummaryKind; body: string }; result: null };

  series_get: { args: {}; result: T.SeriesView };
  series_add: { args: {}; result: T.SeriesView | null };
  series_arrange: { args: { keep: number[] }; result: T.SeriesView };
  series_decide: { args: { decisions: T.SeriesDecision[] }; result: null };

  job_start: { args: { kind: T.JobKind; scope: T.JobScope }; result: string };
  job_pause: { args: { id: string }; result: null };
  job_resume: { args: {}; result: null };
  job_cancel: { args: { id: string }; result: null };
  /** The person opened a chapter. True if they have not been this far before. */
  reading_at: { args: { chapterId: string; jump: boolean }; result: boolean };
  /** The passage at the top of the page, to open the book there next time. */
  place_set: { args: { paragraphId: string }; result: null };
  chapter_pictures: { args: { chapterId: string }; result: T.ReaderPicture[] };
  picture_get: { args: { file: string }; result: string };
  /** New chapters from a file, for the open book. */
  chapters_pick: { args: {}; result: T.AddPreview | null };
  chapters_diff: { args: { previewId: string; index: number }; result: T.DiffRow[] };
  chapters_add: { args: { previewId: string; indexes: number[] }; result: number };
  job_list: { args: {}; result: T.JobView[] };

  chapter_tree: { args: {}; result: T.ChapterNode[] };
  chapter_view: { args: { chapterId: string }; result: T.ChunkView[] };
  /** Every passage with this text in the original or the translation. */
  text_find: { args: { query: string }; result: T.TextHits };
  /** New texts to compare with the old ones, for whole passages or words in one. Nothing
   *  is saved. Waits for the model; `chunk_retry_stop` ends it. */
  passage_redo: { args: { paragraphIds: string[]; marked: T.MarkedWords | null; wish: string }; result: T.NewText[] };
  /** Waits for the model and keeps the answer. Only one question at a time; the text does not change. */
  passage_ask: { args: { paragraphId: string; marked: string | null; question: string }; result: T.PassageQuestion };
  /** For display only. In the order of `texts`, `null` where the model gave no usable
   *  answer. Waits for the model, except for texts translated before. */
  notes_translate: { args: { texts: string[]; into: T.TargetLang }; result: (string | null)[] };
  passage_ask_stop: { args: {}; result: null };
  passage_question_delete: { args: { id: number }; result: null };
  bookmark_set: { args: { paragraphId: string; on: boolean }; result: null };
  bookmark_list: { args: {}; result: T.Bookmark[] };
  tokens_validate: { args: { paragraphId: string; text: string }; result: T.TokenIssue[] };
  paragraph_save: { args: { paragraphId: string; text: string; expectedRevision: number }; result: T.ParagraphView };
  paragraph_unlock: { args: { paragraphId: string }; result: null };
  paragraph_history: { args: { paragraphId: string }; result: T.ParagraphVersion[] };
  paragraph_restore: { args: { versionId: number }; result: T.ReaderParagraph };
  issue_accept: { args: { issueId: number }; result: T.ParagraphView };
  issue_dismiss: { args: { issueId: number }; result: null };
  comment_add: { args: { paragraphId: string; category: T.NoteCategory; body: string }; result: T.ReviewComment };
  comment_update: { args: { id: number; body: string }; result: null };
  comment_delete: { args: { id: number }; result: null };
  reading_change: { args: { id: number; reading: string }; result: null };
  reading_remove: { args: { id: number }; result: null };
  /** Waits for the model, which looks at passages translated before readings were kept. */
  readings_add: { args: {}; result: null };
  /** Notes for the reader of the book. `words` stand in the translation. */
  note_add: { args: { paragraphId: string; words: string; body: string }; result: T.TranslatorNote };
  note_change: { args: { id: number; body: string }; result: null };
  note_remove: { args: { id: number }; result: null };
  /** Waits for the model and saves nothing. `null` when it has nothing certain to say. */
  note_draft: { args: { paragraphId: string; words: string }; result: string | null };
  chunk_retry: { args: { chunkIds: string[] }; result: number };
  /** Translates a page that was left out, and then it is a chapter like any other. Waits for
   *  the model; `false` if `chunk_retry_stop` ended it. */
  page_translate: { args: { chapterId: string }; result: boolean };
  chunk_retry_stop: { args: {}; result: null };
  chunk_approve: { args: { chunkIds: string[] }; result: null };
  chunk_unapprove: { args: { chunkId: string }; result: null };
  chunk_approve_clean: { args: { chapterId: string | null }; result: number };

  reader_chapter: { args: { chapterId: string }; result: T.ReaderChapter };
  reader_note: { args: { paragraphId: string; category: T.NoteCategory; body: string | null }; result: T.NoteOutcome };
  question_list: { args: { state: T.QuestionState | null }; result: T.ReaderQuestion[] };
  question_answer: { args: { id: number; answer: string }; result: T.RenamePreview | null };
  question_dismiss: { args: { id: number }; result: null };
  rename_preview: { args: { entryId: string | null; from: string; to: string }; result: T.RenamePreview };
  rename_apply: { args: { previewId: string }; result: string };
  rename_undo: { args: { renameId: string }; result: null };
  uncertain_list: { args: {}; result: T.UncertainPassage[] };
  view_set: { args: { view: T.ViewMode }; result: null };

  export_check: { args: {}; result: T.ExportCheck };
  export_run: { args: { options: T.ExportOptions }; result: string | null };
  export_reveal: { args: {}; result: null };
  link_open: { args: { link: "opencode_keys" | "deepseek_keys" | "ollama_download" | "latest_release" | "source" | "report" }; result: null };
  update_check: { args: { asked: boolean }; result: T.UpdateInfo | null };
  about: { args: {}; result: T.About };
  log_read: { args: {}; result: string };
  log_page: { args: { kind: string; places: string[] }; result: null };
  update_install: { args: {}; result: null };
  app_subscribe: { args: { channel: unknown }; result: T.Snapshot };
}

export type CommandName = keyof Commands;
export type Invoke = <C extends CommandName>(name: C, args: Commands[C]["args"]) => Promise<Commands[C]["result"]>;
