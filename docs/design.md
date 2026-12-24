# iveq: Design Brief, ADRs and Build Plan

Status: M0 and M1 approved on 2026-12-22, M2 built and awaiting a test on Windows, M3 built for the release after 0.2.0 (0.3.0), "Continue a series" (3.14) released in 0.4.0, reading comfort and "Adding chapters to a book" (3.15) in 0.5.0, Simplified Chinese (3.16) and "Questions about a passage" (3.17) in 0.6.0, checks for names, quotation marks and titles, the list of parts in the Editor view in 0.7.0, and valid EPUB 3 with the look of printed books (3.16), readings above words (3.19) and translator's notes (3.20) in 0.8.0, series continued from Chinese volumes (3.14) in 0.8.1, translating marked words again (3.21) and restoring lost books in 0.8.2, and waiting for cheaper hours (3.13), footnotes in the Reader view (3.20) and care for long runs in 0.8.3, and the shelf with covers, more in the Reader view, reading one book while another is translated, help and files from outside (4.1) in 0.9.0, and packages for Linux and, as an experiment, for Mac (5) in 0.9.1, and OpenCode Go in 0.9.2, and updating with one button in 0.9.3. The original brief is a tentative outline, and its choices are tested and changed on evidence; M0 results are in `docs/spikes/m0-results.md`. Versions and external facts were checked on 2026-12-22 (sources at the end).

## 0. Summary and decisions

**Recommendation:** a pure Rust core inside Tauri 2.13, with no sidecar. React/TypeScript UI. One SQLite file per book. EPUB export patches translated text into the original bytes instead of rebuilding the book.

**Decisions (all settled; the bundle identifier in item 7 is my default):**

1. **Decided: the Windows installer ships unsigned.** Recipients know and trust the developer. A short install guide covers the SmartScreen warning ("More info → Run anyway") and explains that PCs with Windows 11 Smart App Control turned on will block the app. Signing can be added later without design changes.
2. **Decided: pause for term review after chapter 1, then run on with hints.** Later `pending_review` terms are injected as clearly labelled, non-binding hints until you approve or reject them. They never become canon without your approval.
3. **Decided: bulk approval is available.** An "Approve all clean chunks" button works per chapter or for the whole book in Editor view. Reader view uses one confirmation at export instead (item 8). Nothing is approved without a human action.
4. **Decided: export is EPUB 3 only, and may change layout.** EPUB 2 books are upgraded. One added stylesheet sets the text horizontally and as books in the target language are set, and ruby readings are dropped. The original CSS stays untouched. HTML, TXT and bilingual HTML export are out of v1.
5. **Decided: an app-managed library.** Books live in the app's local data folder, away from OneDrive, iCloud and Dropbox syncing, which can corrupt live SQLite files. "Save a copy" and "Open a copy" handle backups and sharing.
6. **Decided: Japanese, Chinese and Korean into English, and Japanese and Korean into Simplified Chinese (3.16).** English input and Chinese into Chinese are not planned.
7. **Decided: the app is named `iveq`, under the MIT license.** Dependencies must be MIT-compatible, so GPL crates are ruled out and `cargo deny` enforces this in CI. Bundle identifier: `io.iveq.desktop` unless you prefer another; it is hard to change after the first release.
8. **Decided: one workflow, two views, with Reader view as the default.** Reader view is for someone who knows the story but may not read the source language. They read the English like a book, answer simple questions and point out problems; the LLM does the rest. Editor view is the detailed chunk-by-chunk workspace. Both use the same data and can be switched at any time.
9. **Decided: users bring their own API key, with OpenCode as the main provider.** Setup offers OpenCode first, then DeepSeek, any other OpenAI-compatible service, or a local model. OpenCode's pay-as-you-go balance is the default. Its free models only work inside OpenCode, so they are not offered. Its Go subscription is a separate choice since 0.9.2 (its own address, model list and limits). OpenCode says Go is meant for coding agents, so setup tells people to ask if unsure. iveq sends its own name and a random session ID, as OpenCode asks of other apps.

**Places where I extended or adjusted your brief:**
- Added a void token form, `[[TAG_03/]]`, for images, line breaks and footnote markers.
- IDs use *minimum* padding (`ch01`, later `ch100`). Sorting always uses an ordinal column, because web novels can pass 1,000 chapters.
- `provider_configs` lives in an app-level database, not the project file. A shared project must never be able to send your API key to someone else's server.
- `translated` covers both "awaiting critic" and "critic passed", so chunks get a separate `critic_state`.
- In Reader view, serious critic flags get one automatic fix before a human sees them, and export needs one confirmation instead of chunk-by-chunk approval. Editor view keeps your original rules.

---

## 1. Architecture and ADRs

### ADR-01: Pure Rust core, no sidecar
- **Why:** every need has a maintained Rust crate. A Python or Node sidecar adds a second runtime to sign and notarize on each OS, larger downloads, and process-lifecycle bugs.
- **Verified crates:** `tauri` 2.13.1, `rusqlite` 0.44, `quick-xml` 0.43, `html5ever` 0.40, `zip` 9.10, `reqwest` 0.13, `tokio` 1.55, `keyring-core` 1.1, `aho-corasick` 1.1, `unicode-script` 0.5, `encoding_rs`, `chardetng` 1.0.
- **Avoid:** the `epub` crate (GPL-3.0), and Tauri 3 (still alpha).
- **Cost accepted:** we write our own OPF/NCX/nav handling, a few hundred lines on `quick-xml`.

### ADR-02: EPUB export by byte-span patching
- Ingest records the exact byte range of each translatable block in its source document. Export splices translated text into those ranges, last to first.
- Unchanged ZIP entries are copied raw. `mimetype` is written first and uncompressed.
- Malformed XHTML goes through `html5ever` once at import. That cleaned copy becomes the reference, and the user sees a warning.
- **The finishing step** runs when the layout may change, which is always the case in the app (`layoutOverride`). It works from the original text and never calls a model, so exporting an old translation again improves it too:
  - `structure.rs` decides what each block is: paragraph, heading, sign between scenes, picture, blank line. Plain text becomes a heading only in clear cases (a number on its own, 第一章, or a line of the contents), never three or more in a row. On pages that are mostly not sentences, such as an imprint, blank lines and indents stay.
  - `style.rs` holds the added stylesheet. It uses classes of its own (`iveq-…`), because publishers' classes differ in every book. Theirs are read only for alignment and emphasis dots.
  - `typography.rs` sets quotes, dashes, ellipses and full-width letters. For Chinese, the person chooses 「」 or “”; Japanese books start with 「」. The saved text does not change.
  - `contents.rs` adds headings that the contents lack. A list that already has levels is kept.
  - `package.rs` and `upgrade.rs` make the package and the pages valid EPUB 3: metadata, landmarks, a contents page, and HTML that EPUB 3 dropped. The NCX stays for older e-readers.
  - A change to the layout that conflicts with another is left out. The text always goes in.
- **Not repaired:** files that a book names but does not contain, and links to fonts on the device.
- **Checked** with `scripts/epubcheck.sh` in CI, and with `cargo run -p iveq-ingest --example roundtrip` on 32 real books: no text, picture or link was lost, and 26 have no EPUBCheck errors. The other six have the gaps named above or misspelt attributes.
- **HTML and TXT imports** have no original EPUB to patch, so export builds a simple, clean EPUB 3 from a built-in template (title page, chapters, table of contents, images from HTML).
- **Why not `rbook`** (Apache-2.0, reads and writes EPUB 2/3): it is a good high-level editor, but we need byte-exact control. We use it as an independent check in tests.
- **Key invariant:** exporting with no translations and no layout override yields byte-identical content documents.

### ADR-03: SQLite through `rusqlite` with a single writer
- One dedicated writer thread owns the only write connection. Reads use a small read-only pool.
- WAL mode, `foreign_keys=ON`, `synchronous=FULL`. The WAL is checkpointed and truncated on close, leaving one portable file.
- No transaction is ever open across a network call.
- "Save a copy" uses SQLite's backup API, so it is safe during a run.
- **Rejected:** `sqlx`. Its async pool adds little here and makes single-writer discipline harder to enforce.

### ADR-04: Job and concurrency model
- One coordinator task per project. Long jobs run on `tokio` with a cancellation token.
- **Translation is serial within a book.** Each chunk needs the previous chunk's text, and each chapter needs the previous summary. The critic runs one step behind in parallel.
- A chapter-parallel "fast mode" is possible later, at some cost to consistency. It is not in v1.
- **Pause** finishes the current chunk. **Cancel** aborts the request and returns the chunk to `pending`.
- **Rate limits:** honour `Retry-After`, otherwise use exponential backoff with jitter. A 429 halves that provider's concurrency, which then recovers slowly.
- **Edits during a run:** each paragraph has a `revision`. A result commits only if the attempt is still current, the revision is unchanged and the paragraph is unlocked. If a human edited meanwhile, the human wins and the LLM text goes to version history.
- **One copy at a time:** the core locks its data folder (`in-use.lock`), because two copies would translate the same book twice. The desktop app also brings the open window forward when it is started again. A copy with a folder of its own (`IVEQ_DATA`) is allowed.
- **Crash recovery:** at startup, `translating` becomes `pending` and `running` jobs become `interrupted`. At most the in-flight request per stage is paid for twice.

### ADR-05: Frontend and state sync
- React 19, TypeScript, Vite, TanStack Query (backend data). **Changed in M2:** plain CSS instead of Tailwind and React state instead of Zustand, because the Reader view needed neither. The Editor view did not need TanStack Virtual either: `content-visibility` lets the browser skip rows that are out of sight.
- **Rust is the source of truth.** The UI reads by command, and typed events tell it what to refetch.
- Events travel over one Tauri `Channel`, not the global event system. Tauri documents channels as ordered. Global events can be handled out of order and lack fine-grained capability control.
- Every event carries a sequence number. On a gap or reload the UI refetches a snapshot.
- **Editor:** CodeMirror 6 on the active row only, with tokens as atomic badges. Raw `contenteditable` behaves differently in each WebView, especially with input methods for Asian languages.
- **Types:** `ts-rs` 12 generates TypeScript from Rust. `tauri-specta` 2 is still a release candidate, so we avoid depending on it.

### ADR-06: Secrets
- `keyring-core` plus the per-OS stores: `windows-native-keyring-store`, `apple-native-keyring-store`, `zbus-secret-service-keyring-store`. The `keyring` v4 README points applications using the wider ecosystem to this setup.
- **Linux without Secret Service:** default to "keep for this session only". Offer an opt-in encrypted file with a passphrase (`argon2` + `chacha20poly1305`). Never write plaintext, and never fall back silently.
- Keys are write-only over IPC: the UI can set, test or delete a key but never read it.
- A key is bound to its provider's URL origin. Changing the origin requires re-entering the key.

### ADR-07: Desktop hardening
- Strict CSP with no remote content. No shell, filesystem or HTTP permission for the WebView; file dialogs open from Rust.
- Book content is untrusted. It is rendered as text and badges, never as HTML.
- Files that are dropped on the window or opened with iveq go from the shell to the core. The page hears only the name, and asks the core to open the file that is waiting.
- iveq is listed under "Open with" for EPUB, TXT and HTML, but must not become their default app. On Windows, Tauri's file associations would do that, so they are used only for `.iveq`; `src-tauri/windows/hooks.nsh` registers the others.
- ZIP import limits entry count, expanded size and compression ratio, and rejects unsafe paths. External XML entities are never resolved.
- HTTPS is required except for loopback and private-network addresses. Redirects are not followed.
- DRM-protected EPUBs are detected and refused with a clear message.

### Code layout
```
crates/types      IDs, enums, DTOs, error codes (shared contract)
crates/ingest     parsers, tokenizer, validator, export
crates/store      SQLite, migrations, repositories
crates/llm        provider adapters, retries, cost
crates/pipeline   chunking, context, prompts, QA, coordinator
crates/local      engine and models that run on this computer
crates/app        every command the window can call, keys, library
src-tauri         window, file dialogs, packaging
ui                React app
```
`crates/*` must not depend on Tauri, so the full pipeline can be tested headlessly.

---

## 2. Data model and contracts

### 2.1 Tokens
- Paired: `[[TAG_01]]text[[/TAG_01]]`. Void: `[[TAG_02/]]`. Numbering restarts in each paragraph.
- `token_map` example:
```json
{"01":{"kind":"pair","open":"<em class=\"x\">","close":"</em>"},
 "02":{"kind":"void","raw":"<a epub:type=\"noteref\" href=\"#n1\"><sup>1</sup></a>","label":"footnote 1"}}
```
- **Over the wire** the same markers are sent as `<t1>…</t1>` and `<t2/>`, which used about 23% fewer output tokens in testing. They are converted back before validation.
- Tags wrapping a whole paragraph are lifted out and never shown to the LLM. This removes most converter `<span>` noise.
- Source text that already looks like a token is stored as a void token, so collisions are impossible.
- **Valid means:** every token exactly once, correctly nested, with the same parent token as the source. Siblings may be reordered, because word order changes between languages.

**Not yet translated:** image descriptions (alt text). They sit inside a protected token and need their own handling.

### 2.2 Project database (one per book)
```sql
CREATE TABLE projects (
  id TEXT PRIMARY KEY,
  singleton INTEGER NOT NULL DEFAULT 1 UNIQUE CHECK (singleton = 1),
  title TEXT NOT NULL,
  source_lang TEXT NOT NULL,
  target_lang TEXT NOT NULL,
  source_format TEXT NOT NULL CHECK (source_format IN ('epub','html','txt')),
  style_brief TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(style_brief)),
  settings TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(settings)),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
) STRICT;

CREATE TABLE source_files (
  id INTEGER PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  role TEXT NOT NULL CHECK (role IN ('original','canonical_doc')),
  path TEXT NOT NULL,
  sha256 TEXT NOT NULL,
  bytes BLOB NOT NULL,
  UNIQUE (project_id, role, path)
) STRICT;

CREATE TABLE chapters (
  id TEXT PRIMARY KEY,                       -- ch01; ch00 = titles, TOC, metadata
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  ordinal INTEGER NOT NULL,
  source_title TEXT,
  extract_state TEXT NOT NULL DEFAULT 'pending'
    CHECK (extract_state IN ('pending','running','done','failed','skipped')),
  left_out TEXT CHECK (left_out IN           -- why it is not translated (3.22); NULL for the story
    ('title_page','contents','copyright','credits','author','chosen')),
  UNIQUE (project_id, ordinal)
) STRICT;

CREATE TABLE summaries (
  id INTEGER PRIMARY KEY,
  chapter_id TEXT NOT NULL REFERENCES chapters(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK (kind IN ('chapter_digest','story_so_far')),
  body TEXT NOT NULL,
  human_edited INTEGER NOT NULL DEFAULT 0 CHECK (human_edited IN (0,1)),
  is_current INTEGER NOT NULL DEFAULT 1 CHECK (is_current IN (0,1)),
  created_at TEXT NOT NULL
) STRICT;
CREATE UNIQUE INDEX ux_summary_current ON summaries(chapter_id, kind) WHERE is_current = 1;

CREATE TABLE chunks (
  id TEXT PRIMARY KEY,                       -- ch01_c00
  chapter_id TEXT NOT NULL REFERENCES chapters(id) ON DELETE CASCADE,
  ordinal INTEGER NOT NULL,
  status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN
    ('pending','translating','translated','qa_failed_deterministic','qa_flagged_llm','approved')),
  critic_state TEXT NOT NULL DEFAULT 'not_run'
    CHECK (critic_state IN ('not_run','passed','flagged','error','skipped')),
  retry_count INTEGER NOT NULL DEFAULT 0,
  attempt_id TEXT,                           -- guards against late results
  overlap_paragraph_ids TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(overlap_paragraph_ids)),
  injected_lore_ids TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(injected_lore_ids)),
  summary_id INTEGER REFERENCES summaries(id) ON DELETE SET NULL,
  stale_reason TEXT,                         -- e.g. lore_changed; status is not altered
  last_error_code TEXT,
  approved_at TEXT,
  approved_via TEXT CHECK (approved_via IN ('reviewed','bulk','reader_accepted')),
  auto_fix_count INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT NOT NULL,
  UNIQUE (chapter_id, ordinal)
) STRICT;
CREATE INDEX ix_chunks_status ON chunks(status);

CREATE TABLE paragraphs (
  id TEXT PRIMARY KEY,                       -- ch01_p001
  chapter_id TEXT NOT NULL REFERENCES chapters(id) ON DELETE CASCADE,
  chunk_id TEXT REFERENCES chunks(id) ON DELETE SET NULL,
  ordinal INTEGER NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN
    ('body','heading','list_item','table_cell','caption','footnote','toc_label','alt_text','metadata')),
  source_text TEXT NOT NULL,                 -- tokenized
  source_hash TEXT NOT NULL,
  token_map TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(token_map)),
  doc_path TEXT,
  byte_start INTEGER,
  byte_end INTEGER,
  translated_text TEXT,
  text_origin TEXT CHECK (text_origin IN ('llm','human','suggestion','memory','rename')),
  human_edited INTEGER NOT NULL DEFAULT 0 CHECK (human_edited IN (0,1)),
  revision INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT NOT NULL,
  UNIQUE (chapter_id, ordinal),
  UNIQUE (chunk_id, id)
) STRICT;
CREATE INDEX ix_par_hash ON paragraphs(source_hash);

-- Last line of defence: machine text can never replace a locked human edit.
CREATE TRIGGER trg_human_lock BEFORE UPDATE OF translated_text ON paragraphs
WHEN OLD.human_edited = 1 AND NEW.text_origin IN ('llm','memory','rename')
BEGIN SELECT RAISE(ABORT, 'paragraph_locked'); END;

CREATE TABLE paragraph_versions (
  id INTEGER PRIMARY KEY,
  paragraph_id TEXT NOT NULL REFERENCES paragraphs(id) ON DELETE CASCADE,
  text TEXT NOT NULL,
  origin TEXT NOT NULL,
  batch_id TEXT,                             -- groups one rename so it can be undone
  created_at TEXT NOT NULL
) STRICT;
CREATE INDEX ix_versions_batch ON paragraph_versions(batch_id) WHERE batch_id IS NOT NULL;
CREATE INDEX ix_versions_par ON paragraph_versions(paragraph_id, id);

CREATE TABLE lorebook_entries (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  type TEXT NOT NULL CHECK (type IN
    ('character','location','organization','item','term','style_rule')),
  source_term TEXT NOT NULL,
  target_term TEXT,
  pronouns TEXT,
  speech_style TEXT,
  notes TEXT,
  match_mode TEXT NOT NULL DEFAULT 'auto'
    CHECK (match_mode IN ('auto','exact','word','always')),
  status TEXT NOT NULL DEFAULT 'pending_review'
    CHECK (status IN ('pending_review','approved','rejected')),
  supersedes_id TEXT REFERENCES lorebook_entries(id) ON DELETE CASCADE,
  origin TEXT NOT NULL CHECK (origin IN ('human','prescan','extract','import')),
  evidence_paragraph_id TEXT REFERENCES paragraphs(id) ON DELETE SET NULL,
  revision INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT NOT NULL
) STRICT;
CREATE INDEX ix_lore_status ON lorebook_entries(status, type);

CREATE TABLE lorebook_aliases (
  entry_id TEXT NOT NULL REFERENCES lorebook_entries(id) ON DELETE CASCADE,
  alias TEXT NOT NULL,
  alias_norm TEXT NOT NULL,
  PRIMARY KEY (entry_id, alias)
) STRICT, WITHOUT ROWID;
CREATE INDEX ix_alias_norm ON lorebook_aliases(alias_norm);

CREATE TABLE qa_reports (
  id INTEGER PRIMARY KEY,
  chunk_id TEXT NOT NULL REFERENCES chunks(id) ON DELETE CASCADE,
  attempt_id TEXT NOT NULL,
  pass TEXT NOT NULL CHECK (pass IN ('deterministic','critic')),
  ok INTEGER NOT NULL CHECK (ok IN (0,1)),
  checks TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(checks)),
  created_at TEXT NOT NULL
) STRICT;
CREATE INDEX ix_qa_chunk ON qa_reports(chunk_id, id);

CREATE TABLE qa_issues (
  id INTEGER PRIMARY KEY,
  report_id INTEGER NOT NULL REFERENCES qa_reports(id) ON DELETE CASCADE,
  paragraph_id TEXT REFERENCES paragraphs(id) ON DELETE CASCADE,
  category TEXT NOT NULL,
  severity TEXT NOT NULL CHECK (severity IN ('minor','major')),
  explanation TEXT NOT NULL,
  suggested_revision TEXT,
  based_on_revision INTEGER,
  resolution TEXT NOT NULL DEFAULT 'open'
    CHECK (resolution IN ('open','accepted','dismissed','superseded'))
) STRICT;
CREATE INDEX ix_issue_open ON qa_issues(paragraph_id) WHERE resolution = 'open';

CREATE TABLE review_comments (
  id INTEGER PRIMARY KEY,
  chunk_id TEXT NOT NULL,
  paragraph_id TEXT NOT NULL,
  category TEXT NOT NULL DEFAULT 'other' CHECK (category IN
    ('wrong_name','wrong_speaker','confusing','too_stiff','other')),
  body TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open','applied','resolved')),
  applied_attempt_id TEXT,
  created_at TEXT NOT NULL,
  FOREIGN KEY (chunk_id, paragraph_id) REFERENCES paragraphs(chunk_id, id) ON DELETE CASCADE
) STRICT;
CREATE INDEX ix_comments ON review_comments(chunk_id, paragraph_id, state);

-- Questions a reader can answer from knowing the story.
CREATE TABLE reader_questions (
  id INTEGER PRIMARY KEY,
  chapter_id TEXT NOT NULL REFERENCES chapters(id) ON DELETE CASCADE,
  entry_id TEXT NOT NULL REFERENCES lorebook_entries(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK (kind IN ('pronouns','spelling','term_choice','speech_style')),
  options TEXT NOT NULL CHECK (json_valid(options)),
  best_guess TEXT NOT NULL,
  answer TEXT,
  state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open','answered','dismissed')),
  created_at TEXT NOT NULL,
  UNIQUE (entry_id, kind)
) STRICT;
CREATE INDEX ix_questions_open ON reader_questions(chapter_id) WHERE state = 'open';

CREATE TABLE jobs (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK (kind IN ('prescan','translate','retry','extract','qa','export')),
  scope TEXT NOT NULL CHECK (json_valid(scope)),
  state TEXT NOT NULL CHECK (state IN
    ('queued','running','paused','interrupted','succeeded','failed','cancelled')),
  pause_reason TEXT,
  done_units INTEGER NOT NULL DEFAULT 0,
  total_units INTEGER NOT NULL DEFAULT 0,
  error_code TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
) STRICT;
CREATE UNIQUE INDEX ux_one_active_job ON jobs(project_id)
  WHERE state IN ('running','paused') AND kind <> 'export';

CREATE TABLE llm_calls (
  id INTEGER PRIMARY KEY,
  job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL,
  chunk_id TEXT REFERENCES chunks(id) ON DELETE SET NULL,
  attempt_id TEXT NOT NULL,
  stage TEXT NOT NULL CHECK (stage IN ('translator','extractor','critic')),
  model TEXT NOT NULL,
  prompt_version TEXT NOT NULL,
  input_tokens INTEGER,
  cached_tokens INTEGER,
  output_tokens INTEGER,
  usage_estimated INTEGER NOT NULL DEFAULT 0,
  cost_micros INTEGER,
  latency_ms INTEGER,
  outcome TEXT NOT NULL,
  raw_response TEXT,                         -- kept only on failure
  created_at TEXT NOT NULL
) STRICT;
CREATE INDEX ix_calls_job ON llm_calls(job_id);
```

### 2.3 App database (one per installation)
```sql
CREATE TABLE provider_configs (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('opencode','deepseek','openai_compatible','ollama','hosted_proxy','local','opencode_go')),
  base_url TEXT NOT NULL,
  key_ref TEXT,                              -- keyring lookup name, never the key
  capabilities TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(capabilities)),
  max_concurrency INTEGER NOT NULL DEFAULT 2,
  created_at TEXT NOT NULL
) STRICT;

CREATE TABLE stage_defaults (
  stage TEXT PRIMARY KEY CHECK (stage IN ('translator','extractor','critic')),
  provider_id TEXT NOT NULL REFERENCES provider_configs(id) ON DELETE CASCADE,
  model TEXT NOT NULL,
  temperature REAL,
  extra TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(extra))
) STRICT;

CREATE TABLE model_prices (
  provider_kind TEXT NOT NULL,
  model TEXT NOT NULL,
  effective_from TEXT NOT NULL,
  rates TEXT NOT NULL CHECK (json_valid(rates)),   -- includes peak windows
  user_override INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (provider_kind, model, effective_from)
) STRICT;

CREATE TABLE library (
  project_id TEXT PRIMARY KEY,
  path TEXT NOT NULL UNIQUE,
  title TEXT NOT NULL,
  last_opened_at TEXT
) STRICT;
```

**Migrations:** numbered and forward-only, tracked with `PRAGMA user_version` by a small built-in runner (`rusqlite_migration` does not support `rusqlite` 0.44 yet). The app copies the project file before migrating, and refuses files from a newer app version.

### 2.4 Chunk state machine
- `pending` → `translating` → deterministic checks → `translated`, or `qa_failed_deterministic` once retries run out.
- `translated` → critic → stays `translated` (passed or minor issues), or becomes `qa_flagged_llm` (any major issue).
- `translated` or `qa_flagged_llm` → `approved`, by human action only.
- `approved_via` records how: `reviewed`, `bulk`, or `reader_accepted` (the single export confirmation in Reader view). The app never presents `reader_accepted` text as reviewed.
- **Uncertain passage** (Reader view) means a paragraph with an open major issue. It is a label for readers, not a new status.
- **Clean**, for bulk approval, means `translated`, critic passed, not stale, and no open issues or comments. Titles and contents labels are never reviewed for meaning, so for them passing the other checks is enough. The panel shows the counts, says that clean is no proof of a right translation, and adds a note when a local model did the checks. It asks for no further confirmation.
- Editing never approves. "Save and approve" is one shortcut for two separate decisions.
- `qa_failed_deterministic` must pass the deterministic checks again after a human edit before it can be approved.
- Any edit to an `approved` chunk, or a comment on it, returns it to `translated`. While a chunk is translated again it keeps its status and text until the new text is saved, so a failure loses nothing.
- Remarks on a chunk approved as `reviewed` stay stored but no longer count as uncertain. They come back if the approval is taken back.

### 2.5 Lorebook JSON
```json
{"format":"novel-lorebook","version":1,"source_lang":"ja","target_lang":"en",
 "entries":[{"type":"character","source_term":"黒崎","target_term":"Kurosaki",
   "aliases":["黒崎さん"],"pronouns":"he/him","speech_style":"blunt, short sentences",
   "notes":"","match_mode":"auto","status":"approved"}]}
```
- Imports are schema-checked and size-limited, and arrive as `pending_review`. An import preview offers "Approve all" as an explicit choice.
- Unknown fields are ignored with a warning. A higher `version` is refused.

### 2.6 IPC commands
All return `Result<T, AppError>`, where `AppError = {code, message, retryable, details?}`.

**Library and ingest**
- `library_list() -> ProjectCard[]`
- `project_open(projectId) -> ProjectOverview`, `project_close()`, `project_delete(projectId)`
- `project_save_copy() -> path?`, `project_open_copy() -> projectId?` (native dialogs)
- `project_restore(projectId, fromBackup) -> bool` for a missing or damaged book, from the copy kept before an upgrade or a file the person chooses
- `project_rename(projectId, title)` (the name on the shelf; the title inside the translation stays)
- `file_open() -> OpenedFile`, `file_decline()` (the file that was dropped on the window or opened with iveq)
- `cover_get(projectId) -> data URL?` (made on first use, then kept)
- `ingest_pick_file() -> IngestPreview?` (detected chapters, encoding, warnings)
- `ingest_commit(previewId, {title, sourceLang: 'ja'|'zh'|'ko', chapterRules}) -> projectId`

**Providers**
- `provider_list()`, `provider_save(config)`, `provider_delete(id)`
- `provider_set_key(id, key, storage)`, `provider_delete_key(id)`
- `provider_test(id, model) -> {ok, latencyMs, capabilities, error?}`
- `provider_models(id) -> ModelInfo[]` (names, live prices, and which ones iveq can use)
- `local_state(check) -> LocalState`, `local_pick_file() -> LocalModel?`, `local_setup(modelId)`, `local_cancel()`, `local_remove(modelId)`; progress arrives as `local.changed`
- `stage_settings_get()`, `stage_settings_set(stage, settings)`
- `cost_estimate() -> {perChapter, total, low, high, assumptions}`

**Context and lorebook**
- `lore_list({status?, type?, query?, page})`, `lore_upsert(entry, expectedRevision)`
- `lore_review(ids, 'approve'|'reject')`, `lore_delete(id)`
- `lore_impact(id) -> chunkIds[]`, `lore_import() -> ImportPreview?`, `lore_import_commit(previewId, approveAll)`, `lore_export() -> path?`
- `summary_get(chapterId)`, `summary_set(chapterId, kind, body)`

**Jobs**
- `series_get() -> SeriesView` (volumes, names waiting for a decision, recap), `series_add() -> SeriesView?` (opens the file dialog), `series_arrange(keep: number[])` (order and removal), `series_decide(decisions)` (all or nothing; no name means "not the same name")
- `job_start(kind, scope) -> jobId`, `job_pause(id?)` (only that run, if it is still the current one), `job_resume()` (does nothing new if the book is already being translated), `job_cancel(id)`, `job_list()`, `reading_at(chapterId, jump) -> further`, `place_set(paragraphId)`, `chapter_pictures(chapterId)`, `picture_get(file) -> data URL`
- `chapters_pick() -> AddPreview?` (opens the file dialog and compares), `chapters_diff(previewId, index) -> DiffRow[]`, `chapters_add(previewId, indexes) -> count`

**Review**
- `chapter_tree() -> ChapterNode[]` (with titles; the window filters), `chapter_view(chapterId) -> ChunkView[]`
- `text_find(query) -> TextHits` (both languages, in book order, ignoring case, width and punctuation; lists the first 100)
- `passage_redo(paragraphIds, marked?, wish) -> NewText[]` (new texts to choose from, for up to 40 passages or for words in one; saves nothing; `chunk_retry_stop` ends it)
- `passage_ask(paragraphId, marked?, question) -> PassageQuestion` (one at a time; the text does not change), `passage_ask_stop()`, `passage_question_delete(id)`
- `bookmark_set(paragraphId, on)`, `bookmark_list() -> Bookmark[]` (in book order; bookmarks never count as something to check)
- `note_add(paragraphId, words, body)`, `note_change(id, body)`, `note_remove(id)`, `note_draft(paragraphId, words) -> string | null` (the last one waits for the model and saves nothing)
- `reading_change(id, reading)`, `reading_remove(id)`, `readings_add()` (the last one waits for the model)
- `notes_translate(texts, into) -> (string | null)[]` (for display only; `null` where the model gave no usable answer; one call at a time)
- `tokens_validate(paragraphId, text) -> TokenIssue[]`
- `paragraph_save(paragraphId, text, expectedRevision) -> ParagraphView`
- `paragraph_unlock(paragraphId)`, `paragraph_history(paragraphId)`, `paragraph_restore(versionId)`
- `issue_accept(issueId)`, `issue_dismiss(issueId)`
- `comment_add(paragraphId, category, body)`, `comment_update(id, body)`, `comment_delete(id)`
- `chunk_retry(chunkIds) -> count` (changed passages), `chunk_retry_stop()`
- `chunk_approve(chunkIds)`, `chunk_unapprove(chunkId)`, `chunk_approve_clean(chapterId?) -> count`

**Reader view**
- `reader_chapter(chapterId) -> {title, paragraphs[]}` (clean English, with source on request)
- `reader_note(paragraphId, category, body?) -> NoteOutcome` (says which fix the app proposes)
- `question_list(state)`, `question_answer(id, answer) -> RenamePreview?`, `question_dismiss(id)`
- `rename_preview(entryId?, from, to) -> {matches[], lockedSkipped}`, `rename_apply(previewId)`, `rename_undo(renameId)`
- `uncertain_list() -> UncertainPassage[]`
- `export_reveal()` (shows the saved file in its folder), `link_open(link)` (one of six fixed links, never an address from the page)
- `view_set('reader'|'editor')`

**Export and app**
- `export_check() -> {blockers[], warnings[]}`
- `export_run({allowDraft, acceptAsReader, layoutOverride, chineseQuotes}) -> path?` (native save dialog)
- `about() -> {version, system}`, `log_read() -> string`, `log_page(kind, places)` (a fault in the page: its kind and where in the code)
- `update_check(asked)` (asks GitHub for the latest release; `asked` also when it was asked today), `update_install()`, `app_subscribe(channel) -> Snapshot`

### 2.7 Events (on the `app_subscribe` channel)
Each is `{seq, projectId?, type, payload}`:
- `job.state`: `{jobId, state, pauseReason?, errorCode?}`
- `job.progress`: `{jobId, done, total, currentChunkId?}`, at most 4 per second
- `series.progress`: `{done, total}` while earlier volumes are read
- `job.backoff`: `{jobId, providerId, resumeAt, reason}`
- `job.usage`: `{jobId, inputTokens, cachedTokens, outputTokens, costMicros, estimated}`
- `chunk.changed`: `{chunkId, status, criticState, openIssues}`
- `paragraph.changed`: `{paragraphId, revision}`
- `questions.changed`: `{openCount}`
- `lore.changed`: `{pendingCount}`; `summary.changed`: `{chapterId}`
- `app.close_asked`: the window should ask whether to stop the run and close
- `app.file_waiting`: `{file: {name, problem?}}`; `app.file_over`: `{over}` while files are held over the window
- `update.available`: `{version}`, not sent yet
- `update.progress`: `{done, total}` in bytes
- `update.installing`: the books close and the new version is being installed

---

## 3. LLM pipeline

### 3.1 Context budget (starting values, tuned in M1)
- Source chunk: target 1,500 tokens, maximum 2,500 tokens or 40 paragraphs. Prefer boundaries at scene breaks.
- Rules, style brief and examples: up to 1,500. Summary: up to 800. Lorebook: up to 1,000. Overlap: up to 400.
- Output reserve: 2.5 times the source estimate.
- A paragraph over the maximum gets its own chunk and is never split.
- Chunk boundaries freeze once a chapter starts. Changing chunk size affects untouched chapters only.
- **Small local models:** a compact profile with 500-token chunks and shorter context.
- **Token counting:** a per-script estimate, corrected continuously from the provider's reported usage. No single tokenizer fits every provider.

### 3.2 Prompt order
1. Fixed rules, then style brief and examples (same for the whole book)
2. Rolling summary (same for the chapter)
3. Matched lorebook entries, then overlap, then source paragraphs (new each chunk)

Order matters for cost. DeepSeek caches repeated prefixes automatically, and `deepseek-flash` cache hits cost 1/50 of misses. The output schema is also kept identical on every call, so it should not disturb the prefix.

### 3.3 Rolling summary
- Each chapter yields a digest (about 100 tokens) and an updated "story so far" (up to 500 tokens).
- Context contains the story so far plus the last three digests, so it stays bounded however long the book is.
- Every 10 chapters, the story is rebuilt from the digests instead of the previous summary, which limits accumulated error.
- Human-edited summaries are never overwritten and feed the next chapter. Editing an old one marks later chapters stale but does not rerun them.

### 3.4 Overlap
- Up to 8 translated paragraphs just before, from the same chapter, source and translation, marked read-only, within about 1,000 tokens. *Measured:* with 2, the model often could not tell who a sentence without an object is about (`docs/spikes/dropped-objects.md`).
- Overlap never crosses a chapter boundary or includes a failed paragraph.
- If the model returns an overlap ID, it is discarded and logged.

### 3.5 Alias matching
- Match on text with tokens removed, so a name split by italics still matches. Normalize with NFKC and case folding, and keep a map back to the original positions.
- One `aho-corasick` pass, longest match wins.
- **Japanese and Chinese:** no word boundaries. One-character aliases need explicit opt-in. Simplified and traditional forms are separate aliases.
- **Korean:** check the left boundary only, because particles attach on the right.
- **Latin-letter terms inside CJK text:** whole-word matching.
- **Pending terms:** matched the same way, but sent in a separate "unconfirmed suggestions" block, after approved entries and first to be dropped over budget. An approved entry always wins over a pending change to it. Rejected terms are never sent. The critic checks `glossary_violation` against approved entries only.
- Hints used are also recorded in `injected_lore_ids`. Rejecting or changing one marks the chunks that used it stale.
- Over budget, rank by type (characters first), then frequency in the chunk. Dropped entries are logged.

### 3.6 Translator contract
Input block:
```json
{"overlap_read_only":[{"id":"ch01_p011","source":"...","translation":"..."}],
 "locked_read_only":[{"id":"ch01_p013","source":"...","translation":"..."}],
 "translate":[{"id":"ch01_p012","text":"[[TAG_01]]待て[[/TAG_01]]、と彼は言った。"}]}
```
Output schema:
```json
{"type":"object","additionalProperties":false,"required":["paragraphs"],
 "properties":{"paragraphs":{"type":"array","items":{
   "type":"object","additionalProperties":false,"required":["id","text"],
   "properties":{"id":{"type":"string"},"text":{"type":"string"}}}}}}
```
**Structured output levels**, chosen by a probe during "Test Connection":
1. Strict JSON Schema response format
2. Strict tool call (DeepSeek, currently on its beta URL)
3. JSON mode plus our own validation
4. Delimited plain text, for weak local models

**Provider details the adapters must handle:**
- **OpenCode** serves every text model through one OpenAI-style address, `https://opencode.ai/inference/openai/v1`, so one adapter covers them all. Its public model list includes prices, context size and structured-output support. Models marked free are hidden, with the reason shown.
- **DeepSeek** turns thinking on by default and then silently ignores `temperature`. We send thinking disabled for the translator unless the user enables it.
- **DeepSeek** JSON mode can return only whitespace with a normal finish. Treat that as a retryable empty response.
- **Models on this computer** (after 0.1.0): iveq runs llama.cpp itself, in `crates/local`. The user said Ollama is not necessary.
  - *Why:* its Vulkan build is a 31 MB download for NVIDIA, AMD and Intel graphics, against 2.1 GB for Ollama's installer, and leaves no background program behind.
  - *Downloads:* engine and models are pinned by address, size and SHA-256. They continue after an interruption and get their final name only after the check.
  - *Choice:* the engine reports the graphics memory. A model is recommended if it fits there with 16k tokens of context. Without a separate card, only the two small models are, and only within half of the computer's memory. Users may pick any model, or their own `.gguf` file, which only the file dialog can name. It is never copied or deleted.
  - *Running:* one process, listening on 127.0.0.1 at a random port with a random key. It ends with the app, even after a crash (not on macOS), and unloads the model after 10 idle minutes.
  - *Thinking* is off for local models because it multiplies the time.
  - *Measured:* the smallest model works on built-in graphics at about 25 tokens per second, but drops sentences, and its own critic does not notice (`docs/spikes/local-models.md`). The three larger models and their memory limits are still only estimates.
- **Ollama** stays available for people who already use it. It defaults to a 4k context below 24 GiB of VRAM, too small for our normal prompt. We use its native API to set context size, and treat reported input far below our estimate as truncation.

### 3.7 Retry and escalation
- **Network errors, 5xx, 429:** back off, up to 6 tries. These do not count toward `retry_count`.
- **Invalid key or no credit:** pause the job immediately and ask the user.
- **Output cut off:** split the request in half by paragraph. The stored chunk does not change.
- **Refusal or content filter:** no blind retries. Mark `provider_refusal` and offer another model for that chunk.
- **Deterministic check failure**, up to 3 attempts:
  1. Resend only the failing paragraphs, with exact errors ("`ch01_p012`: `[[/TAG_01]]` missing").
  2. Translate each failing paragraph separately.
  3. Mark `qa_failed_deterministic` and continue with the next chunk.
- Passing paragraphs are saved between attempts. Three failed chunks in a row pause the job, since that points to a bad model or setting.

### 3.8 Comments and locks in retry prompts
- Locked paragraphs appear only under `locked_read_only`, never in `translate`. The database trigger backs this up.
- Each comment sits beside its paragraph, with the previous translation: `{"id":"ch01_p012","text":"...","previous":"...","reviewer_comments":["Too formal"]}`.
- **As built:** only paragraphs with a comment, a failed check or an outdated term are translated again. Changing the others would mean reviewing them again. Without any of these, the whole chunk is redone.
- This runs beside a translation job, one request from the user at a time, and can be stopped.
- A comment on a locked paragraph stays open after a retry and offers to unlock it.

### 3.9 Extractor contract (pre-scan and post-chapter)
```json
{"chapter_digest":"...","story_so_far":"...",
 "entries":[{"action":"new","target_entry_id":null,"type":"character",
   "source_term":"黒崎","target_term":"Kurosaki","aliases":[],"pronouns":null,
   "speech_style":null,"evidence_paragraph_id":"ch01_p012","reason":"..."}]}
```
- `action` is `new` or `update`. Code, not the model, checks that `source_term` occurs in the cited paragraph; if not, the entry is dropped.
- Everything is stored as `pending_review`. Updates point at the approved entry via `supersedes_id`, and the UI shows a diff.
- Previously rejected terms are not proposed again.
- Extraction failure never blocks translation. The previous summary is carried forward with a warning.

### 3.10 Deterministic QA
- `all_paragraphs_present`: exact ID set, no duplicates, no empty text.
- `tokens_valid`: the rules in 2.1.
- `no_source_script_leak`: flag any Han, kana or Hangul left in the English text, except in approved target terms. CJK punctuation such as 「」 is a separate, minor warning.
- `length_ratio_ok`: a range per source language, checked over the chunk, and per paragraph only above 40 characters. Ranges are calibrated from sample books in M1.
- A human can dismiss a script or length failure. ID and token failures can never be dismissed.
- **Measured ranges**, in English characters per source character: Japanese 1.4–5.5 (median 2.65), Chinese 2.2–8.0 (4.2), Korean 1.2–5.0 (2.3). For Chinese output: 0.4–1.5 (Japanese 0.68, Korean 0.83).
- **Usable but suspicious text:** if only a script or length check still fails after three tries, Reader view keeps the text and lists it as an uncertain passage. Editor view marks the chunk `qa_failed_deterministic`. A paragraph that is mostly source script always counts as untranslated.
- **Names** (`names.rs`, Japanese sources): code learns how the book writes each name from the paragraphs translated so far, because the glossary only grows at the end of a chapter. A capitalized word belongs to the Japanese word that appears where it does. If the source has a name and the translation has a misspelling of it, or an unknown Japanese name instead, the paragraph is tried again with the right name (`names_consistent`). Names that the glossary lacks are also sent along as unconfirmed suggestions. For Chinese only names from the glossary are compared, character by character.
- **Set right without the model** (`tidy.rs`): Japanese quotation marks, marks missing around a line of speech, lines without words such as 「………」, and indents. A Chinese translation is indented where the book is; an English one never is.
- **Why:** a full novel (`docs/spikes/full-novel.md`) had these mistakes in parts that the critic had passed.

### 3.11 Critic contract
```json
{"issues":[{"paragraph_id":"ch01_p012","category":"tone_drift","severity":"major",
  "explanation":"...","suggested_revision":null}]}
```
- Categories: `unnatural_dialogue`, `cadence`, `glossary_violation`, `tone_drift`, `mistranslation`, `omission`.
- **Tested:** the critic checks meaning only (`mistranslation`, `omission`, `glossary_violation`) with thinking on by default. On `deepseek-flash` that found 26 of 28 planted errors, against 21 without thinking. Real runs put its cost at about $0.80 per novel. Style categories are an Editor view option. See `docs/spikes/m1-decisions.md`.
- **Context:** the critic also gets the story so far and the overlap, for understanding only. For each spoken line it settles who is there to hear it, because Japanese leaves out objects and translators then write "you". An automatic fix gets the same context.
- **Remarks in the wrong place:** a critic sometimes names a neighbor of the paragraph it means. If a remark quotes six or more characters of the original that only one other paragraph of the part has, it moves there, without its suggestion. A remark that speaks of the next or previous paragraph stays. One that ends by finding nothing wrong is dropped.
- Suggestions pass token validation first. An invalid one shows as an explanation without an Accept button.
- "Accept Suggestion" counts as a human decision, so it sets `human_edited`. It is refused if the paragraph has changed since the critique.
- Critic failure never blocks work: the chunk stays `translated` with `critic_state = error`. The next run of the job reviews it again.
- **Editor view:** major issues are not retried automatically; the human decides.
- **Reader view:** see 3.12.

### 3.12 Reader view automation
- **Automatic fix:** each chunk with major issues gets one retry of the flagged paragraphs, with the critique in the prompt. The result must pass the deterministic checks, then goes to the critic again.
- The new text is kept only if it has fewer major issues. Otherwise the earlier text stays. Anything still flagged becomes an uncertain passage.
- The job records which policy applied when it started. Switching views mid-run never changes a running job. A paused job continues under the view that is open then.
- **Questions:** code builds them from pending lorebook entries using fixed templates, with the extractor's proposal as the best guess. At most 10 after chapter 1 and 3 per later chapter, most frequent terms first.
- Answering approves the entry, so it is still a human decision. Unanswered questions stay pending and are used only as hints.
- **"Something's off" notes** map to fixes: wrong name → rename; wrong speaker, confusing or too stiff → re-translate that paragraph with the note. There is no offer to change the tone of later chapters: such an instruction hardly changes the text (`docs/spikes/tone.md`).
- **Rename everywhere** is deterministic: whole-word replacement, including possessives, in unlocked paragraphs and never inside tokens. It shows a preview, saves history and can be undone.
- A pronoun change cannot be done by find-and-replace. The passages that mention the person are translated again when the run continues, or from an "Update the text" button once the book is finished.
- A remark redoes one paragraph at once, even while the book is being translated. The old version can be restored, which locks it like an edit.

- **As built:** the corrected text is prepared and reviewed off to the side, then saved in one step with the review. No half-fixed state can be left behind by a crash. The comparison is per paragraph, so one bad fix does not discard the good ones.
- Titles and contents labels are not reviewed. A title is translated once and used wherever the book repeats it, so contents, cover pages and headings always match (`titles.rs`). What counts as a title is a heading or anything the contents list. One found on three or more pages becomes a pending term and a question after the first chapter; another answer renames it everywhere.

### 3.13 Cost
- Cost is the provider's reported usage multiplied by the price. OpenCode prices come live from its model list; other providers use a dated price table that users can override. The UI always labels it "estimated".
- DeepSeek charges double on weekdays at 01:00–04:00 and 06:00–10:00 UTC. The estimator accounts for this. "Wait for cheaper hours" (`off_peak`, kept with the book) holds every request of a run back until they end; the run stays active and says until when. What a person asks for meanwhile, such as translating a passage again, is sent at once.
- **Measured** on `deepseek-flash`, off-peak: a novel of 150 chunks (225,000 characters) costs about $1.10, or double at peak. About $0.80 of that is the critic with thinking on, and users can turn thinking off. See `docs/spikes/m2-live.md`.
- An optional spending limit pauses the job.
- **Staying ahead:** by default only the chapter being read and the next two are translated. The job then pauses with `read_ahead`, and `reading_at(chapterId, jump)` continues it when a later chapter is opened. This is the one pause that ends without a button, because the person chose it at the start; every other pause still waits. The furthest chapter counts, so going back changes nothing.
- A chapter past the prepared ones is not started by opening it, because everything before it has to be translated first. The page says how many chapters that is and roughly what they cost. Titles and contents are translated with the last chapter. "Translate the whole book" switches this off, and with it the two stops about names (after the earlier volumes and after chapter 1). The start panel says that names may then be wrong and that correcting them can cost extra. The questions stay open, and the finished book points to them.
- **Long runs:** while a run is active, the desktop shell holds the system's "do not sleep when idle" request (`Host::working`), also while it waits for cheaper hours. The page sends a notification when a run ends and the window does not have the focus. Closing the window in the middle of a run asks first; closing it again always works, even if the page hangs.
- Reader view estimates include a margin for automatic fixes.

---

### 3.14 Continuing a series

For a volume whose earlier ones exist only in translation, in English or Simplified Chinese. They must be in the language that the new volume is translated into. The test behind these choices is in `docs/spikes/series-matching.md`.

- **Part of the translation job,** before its first chapter. Pausing, limits and retries work as usual, and each answer is saved (`series_steps`), so a stopped run repeats nothing.
- **Steps:** read the English in parts (names and what happens), merge each volume into the story so far, take a voice sample, scan the original for names, search it for likely spellings of the English names, then compare both lists with thinking on.
- **Code decides what is believable.** A name must occur in the text it is said to come from. Rare misspellings of common names are dropped. Names in Latin letters need no model.
- **Every match is a `pending_review` lorebook entry** (`origin = prescan`) with its other translations in `series_matches`. The latest volume's most used one is suggested. Nothing is approved without a person; until then matches are only hints.
- **The job pauses** (`series_review`) before anything is translated.
- **The recap** is the story summary of chapter 0, so chapter 1 sees it like any earlier chapter. When the story is rebuilt from digests, the recap goes in first.
- **The voice** and up to two short passages join the style brief, unless it already has a voice.
- An unusable answer is saved as empty, and the book is translated without it.
- Replacing the volumes forgets suggestions but keeps every decision a person made.
- **Adding volumes** happens on the start panel, beside the price, which then includes them. Several files can be chosen at once and are sorted by the numbers in their names. A file that looks Japanese, Chinese or Korean is refused. The panel says which service receives the texts, and warns if a local model will do the reading.
- **Checking names** is one list in both views: doubtful ones first, each with its original sentence and other translations. One button approves the whole list and continues. Enter in a field does not, and corrections survive closing the list. "Not the same" removes the entry, so the name is collected like any new one.
- **Chinese volumes** follow the same steps with prompts of their own (`series_prompt.rs`); the measured English ones are unchanged. What differs in code: there are no spaces, so every place where a name occurs counts, and no capital letters, so rare words are dropped only if the model calls them terms. Names that differ by one character are never taken for misspellings, because they are often siblings. Parts are 9,000 characters instead of 24,000, which is about the same amount of story.
- **Traditional Chinese volumes are refused,** with the reason, because their names could not be used in a simplified text.
- **Surnames stay surnames** (`short_names.rs`). The model matches a surname alone to the full name, in both languages, which would put the full name in every place. Code then suggests the part that fits, with the full name as another choice. In English it is the part that sounds like the original's reading; in Chinese, the piece that the volumes use by itself. If a name is clearly short but the part is not, it goes to "Please check".
- One real run with Chinese volumes (*Bakemonogatari*, 2026-12-23) found nearly all full names of people. It also showed the surname problem and missed several forms of address and invented words. The instructions were changed for the missed words, which has not been measured again.
- Names left unchecked stay suggestions. They can be reviewed later in the Editor view's glossary.

### 3.15 Adding chapters to a book

For web novels that grow. The file usually holds only the new chapters, but the whole novel again works too.

- **Comparing** (`ingest/compare.rs`) goes by paragraphs, ignoring spaces. A chapter that shares half of its longer paragraphs with one in the book is the same chapter, changed. New chapters are those after the known ones. A new chapter between known ones is reported and left out. Pages that are not part of the story (3.22) start unticked, and unticked chapters are not added. Those at the end of the book do not count as its last chapter, but are recognised when the file has them again.
- **A changed chapter keeps the book's version.** The person sees the original text of both, side by side.
- **Merging** (`ingest/append.rs`) puts the new pages and pictures into a folder of their own (`iveq-added-N`) in the stored book file. Existing pages keep their exact bytes. The package file and contents lists grow, so the stored positions of their labels move by the same amount.
- **Saved in one transaction:** book file, chapters, moved positions and new contents labels. The labels get a chunk of their own if the contents were already divided.
- **Going on:** a finished job becomes paused with `read_ahead`, so translation follows the reader into the new chapters. If the person chose the whole book, it waits for Continue, because more chapters cost more.
- Not possible while a translation runs.
- EPUB 3 pages in an EPUB 2 book, or the reverse, keep their own DOCTYPE. EPUBCheck reports that (HTM-004). Everything else about a merged book passes.

### 3.16 Simplified Chinese output

Measurements are in `docs/spikes/chinese-output.md`.

- **Chosen when a book is added** (`projects.target_lang`, `en` or `zh-Hans`) and fixed after that, because the glossary, summaries and text all depend on it. The last choice is kept in the page's local storage.
- **Each prompt has a version per language.** A test pins the English ones, because changing them needs new real runs. Explanations by the critic and notes in the glossary are in Chinese too, for readers who use the app in Chinese.
- **Leftover source text:** only kana, 々 and Korean letters count. Japanese and traditional character forms are found with the GB2312 character set, which has nearly every simplified character and no others. One is reported if the source has it too, or if there are many. A long line identical to its source is reported as well. The last two are soft, so the text can still be read and saved.
- **Rename everywhere** treats every place in Chinese text as a word, because Chinese has no spaces. The person sees all changes first.
- **Export** marks the book `zh-CN`, which reading apps know best, indents every paragraph by two characters, and sets Chinese fonts, because fonts of a Japanese book may lack simplified characters.
- **Earlier volumes** (3.14) must be in Simplified Chinese too.

### 3.17 Questions about a passage
- The person marks words in the original or the translation, or takes the whole passage, and asks anything. Follow-up questions carry the last six turns.
- **Sent along:** style, glossary, story so far, nearby passages on both sides, and up to six other places with the marked words.
- **Reply:** `{"answer", "suggested_revision"}`. The answer is in the language of the question. A new version is offered only if its tokens are valid, and is used only on request. It then counts as the person's own text.
- The critic's model answers, or the translator's if the critic is off. The cost counts toward the book's spending limit and is recorded under `critic`.
- One question at a time, also during a run.
- **Kept with the book** in `passage_questions`, without asking. They never count as something to check, never affect approval and are not exported, but they do travel with a copy of the book file.
- **Quiet by default:** a passage shows "AI answer" only while its text is the one an answer was about or suggested. Others fold away under "Earlier questions", and are marked `outdated` when sent along. Comments are not used for this, because they are instructions for the next translation.
- **Tried once** on `deepseek-flash` with six questions ($0.004): it defended correct wording against a wrong objection and admitted what the text did not say, but misread a word it romanized. The prompt now asks for no romanization; that change has not been tried on a real model.

### 3.18 Notes in the language of the interface
Summaries, remarks and glossary notes are in the language of the book, because the model reads the summaries and notes again. Someone who uses iveq in the other language sees a translation of them.

- **The original is never replaced.** Prompts use only the original, and only the original can be corrected. The summary drawer shows the translation and opens the original for editing.
- A text is translated when it is first shown, together with the others on the screen (up to 20 per request), and kept in the book's file under a hash of the original. A changed original therefore gets a new translation. Until it is ready, or if the service fails, the original is shown.
- A text counts as Chinese or English by what most of it is written in, so notes that quote the other language are left alone.
- The extractor's model translates. The cost counts toward the book's spending limit. In a test with 14 notes from a real novel, two of them long summaries, it took 14 seconds and cost $0.002.
- **Names stay as the novel writes them**, also in a Chinese sentence about a book in English. The first version of the prompt gave the model the original names too, and it then put half-Japanese names such as 战场ヶ原ひたぎ into the summary. Now it only gets the names used in the book.

### 3.19 Readings above words
Some Japanese novels print a second reading above a word that says something else, such as 単独 read as "solo". Printed novels in Chinese keep these. Only books from Japanese into Chinese get them; English books never do, because ruby looks foreign there and the translator already sees the reading.
- **Candidates are chosen without a model:** words whose reading has no hiragana. In one novel 3,553 of 3,615 readings were hiragana, which nearly always gives only the pronunciation. This misses rare cases such as 宇宙 read as そら.
- After a chapter is checked, `ruby.rs` asks the extractor's model which of them matter and which words of the translation they belong to. Code checks that the words are there, and drops readings that share a character with them or that the passage says anyway. The translation prompt, the markers and the saved text do not change.
- Readings are in `annotations`, tied to the words themselves. If an edit removes the words, the reading is not exported and the editor says so. One that a person changed or removed is never made again.
- **Live test** with `deepseek-flash` on the passages of two novels that have candidates: 28 of 51 and 24 of 30 were kept before the last check was added. In the second novel, which the prompt was not tuned on, two of the 24 were wrong; the last check catches one of them. A person can remove the rest in the Editor view.
- Books translated earlier are offered them in the export window. Exporting itself never calls a model.

### 3.21 Translating a few words again
Doing a whole part over is too much when one sentence or phrase is wrong. In the Editor view a person can mark words in a translation, or passages by marking across them, and have only those translated again, with or without saying what should change. Without a marking it is the whole passage.
- **Only the marked words can change.** The model gets the passage cut in three (before, marked, after) and returns just the middle, which code puts in place. So the rest stays the same to the letter, whatever the model does. Half-marked words count as whole, and a marking takes in the other half of a formatting marker beside it. Repeated surroundings are cut off; damaged markers or leftover source text get one more try.
- The window sends the position and not only the words, because "the rain" may be there twice, and the revision it was counted in.
- Whole passages use the translator's normal prompt, with the passage's old text and the person's wish, so they follow the same checks.
- **It is a proposal.** The new text is shown against the old one and saved only on request, as an edit by a person. So passages someone wrote can be tried too, and there is no review by the critic: a person has just compared the two. A proposal is not kept when iveq closes.
- The translator's model does the work, one request at a time, together with "Translate again" for parts.
- Not yet measured with a real model.

### 3.22 Pages that are not part of the story
Title pages, contents, copyright notices, credits and author bios were translated like chapters. In one real book, four such pages with about 440 characters took 4 minutes and 35,000 output tokens before the prologue began, and the copyright page used up the stop for questions about names.

- **Recognised without a model** when a file is read (`ingest/pages.rs`), by the name or first line of a page, by its wording (legal notices, `role: name` lines, the book's own title and author), and by matching the contents list. Front and back pages are treated the same.
- **When in doubt, a page is translated.** A page over 1,500 characters, one that starts with a chapter heading, or one with a line of dialogue is never left out, unless it opens with a name such as 目次, where quotation marks hold titles. Phrases that stories use too, such as 未经许可 or 著作権法, count only in a line about copying. Blurbs, afterwords and chapter title pages are kept. If every page of a file matches, all are kept.
- **Measured** on 37 Japanese and Chinese books: 121 pages were left out, none of them story. About 15 notices or credits were missed, which costs a short request each. The start marker in the file did not help: 10 of 28 books have one, always on a page without text. Taking the first long page would lose prologues of 200 to 450 characters.
- **It only sets the ticks.** The person can change any of them before adding the book. `chapters.left_out` keeps the reason, `chosen` if the person unticked a page. The text is kept too, but translation, cost, progress and export pass over it. Books from older versions do not change.
- **Reading one** shows the original and "Translate this page", in both views. It never makes the translation run further ahead, and neither does looking at it again once it is translated. Illustrations between such pages are shown at the start of the first chapter of the story.
- **Translating one later:** the page stays marked as left out until all of it is translated, because a run that starts or stops meanwhile puts back whatever is half done, and because gaps would hold up an export. If it fails or is stopped, the finished parts are kept unseen and the next try goes on from there. In both views small doubts become remarks and not a failed part, which nobody could mend on such a page. A page that iveq recognised brings no names and no summary. One that the person left out does, on the next run. The button appears once the translation of the book has begun.

## 4. UI and UX

### 4.1 Screens
- **Library:** book cards with progress, plus Import. A card also says why a translation stopped. With more books there is a search field and a choice of order. Rename and delete are in the card's menu.
  - A card shows the cover the EPUB names, or else its first large picture. A named SVG cover is not shown. Without a cover the card is plain.
  - The first time a card comes into view, a small JPEG is made and kept beside the book as `ID.cover`; an empty file means there is no cover. So listing the shelf reads no pictures, and books from older versions need no migration.
  - Covers are made one at a time. Pictures over 40 megapixels are never unpacked.
- **Setup wizard:** provider (OpenCode first) → key, with a link to where it is created → Test Connection → sample cost.
- **Import preview:** detected chapters, language, encoding, warnings. Pages that are not part of the story are unticked, with the reason (3.22). A chapter without a title shows its first words.
- **Book setup:** term scan, lorebook import. There is no choice of tone: models take it from the original, and the presets hardly changed the text (`docs/spikes/tone.md`).
- **Reader view (default):** the English text laid out like a book, with chapter navigation, a "Something's off" button on each paragraph, tap to see the original, a Questions inbox and an uncertain passages list. No chunks, tokens or status badges.
- **Repeated lines:** a passage says when a quotation in it, or all of it if it has none, is also in 1 to 7 others. Lines under 4 characters are left out, those under 6 must be a whole quotation twice, and lines in more than 8 passages count as common phrases. "Translated differently" appears only if the line can be told apart in both translations (equally many quotations in original and translation). It is a hint and never counts as something to check, because a difference can be intended. The search runs once per opened book, over the original.
- **What would change:** suggestions, answers and earlier versions are shown against the current text, by word, or by character where a script has no spaces. A text with little in common is shown as it is.
- **Editor view:** a chapter picker above a list of the open chapter's parts with their status, bilingual reader, right-hand panel (Lorebook / Summary / Issues), job bar.
- **Export dialog** and **Settings** (providers, per-stage models, prices, updates).
- **Help**, on the shelf and under "More" in both views: common questions, the keys, the version, "Report a problem" and the error log.

**Two books at once**
- One book is translated at a time, but any other can be read and edited meanwhile. The run keeps its own handle to its book (`Running.book`), and every event names the book it belongs to, so a page never shows the progress of another.
- Books have passages with the same ids. That is why nothing is looked up by passage id alone.

**Error log**
- `errors.log` in the data folder has the time and the kind of each failure, never a title, text, path or key. It is cut at 64 KB. Nothing is sent: "Report a problem" opens a form on GitHub in the browser, and the person decides whether to add the log.

**Window**
- Size, position and maximized are kept in `window.json` in the data folder. If that screen is gone, the system chooses a place. Full screen and minimised are not kept.

**Reading in the app**
- The passage at the top of the page is saved with the book (`settings.at`), so a copied book keeps it. Both views open there. It is separate from the furthest chapter, which decides how much is translated.
- Pictures are found in the stored book file when a chapter is opened, so nothing is stored twice and older imports have them too. A page with only a picture ends the chapter before it. Small pictures are left out, because they are ornaments or rare characters drawn as images. SVG drawings are not shown.
- The size of every picture is known before the text is shown, so the page does not move when one loads. For the same reason passages are always laid out in full.
- Appearance (size, font, width, colours) belongs to the computer, not the book, and is kept in the page's local storage.

**Language of the interface**
- English or Simplified Chinese. The first start follows the computer's language; a link at the bottom of the shelf, named in the other language, changes it at once. The choice belongs to the computer. It also decides which language is suggested for the first book, but each book keeps its own.
- **English text is the key** (`ui/src/lib/i18n.ts`, `zh.ts`), so components stay readable and a text without a Chinese version does not compile. "one|many" holds both English forms.
- **The Rust side always writes English.** Stored books, logs and prompts then do not depend on who looks at them, and a book can be opened in either language. The page translates those texts by pattern (`zh-app.ts`). A test searches the Rust code for sentences without a Chinese version, and `e2e/interface.mjs` walks through the app and fails on any English left on screen.
- **What the model writes** follows the book, not the interface: for a book in Chinese, its explanations, notes and summaries are in Chinese. If the interface is in the other language, they are translated for display (3.18).
- The names of file types in file dialogs are the same in both languages. The Windows installer follows Windows.

### 4.2 Main journeys
1. **First run:** the wizard explains what an API key is, links to the provider's page and offers "Use a local model". Users can skip it and still import and look around.
2. **Import to first chapter:** import → confirm chapters → style preset → scan chapter 1 → answer a few questions → translate chapter 1 → read.
3. **Batch run:** estimate → start → pause after chapter 1 for questions (Reader) or term review (Editor) → resume → read finished chapters while it runs. Later questions wait in the inbox and never stop the run.
4. **Read and correct (Reader):** read → "Something's off" → pick a reason → see the proposed fix → apply it here or everywhere.
5. **Review (Editor):** filter Flagged → next issue → accept, edit or comment → re-translate → approve. Fully usable by keyboard.
6. **Export:** Reader confirms once ("Export with 3 uncertain passages?"). Editor: check → fix or override blockers → save → open folder.

### 4.3 Error states
- **Broken token while editing:** the row shows which badge is missing and offers "Insert missing". The draft is kept locally, but saving is blocked until it is valid.
- **Invalid key:** the job pauses, a banner opens the key field, and the job resumes after a successful test.
- **Rate limit:** the job bar shows "Provider is busy, retrying in 0:42". No popup.
- **After a crash:** "Your last run stopped at chapter 7, chunk 3. Everything before it is saved." Resume or Not now. A run never restarts by itself, because it spends money.
- **Edit conflict:** both versions are shown and the user's text is never lost.
- **Missing or broken text in Reader view:** "2 passages couldn't be translated", with Try again, Try another model, or Open in Editor view. These always block export unless it is saved as a draft; broken tokens block even a draft.
- **Honest quality notice:** Reader view states at setup and export that the text is machine-translated and some mistakes may go unnoticed.
- **Export gate (Editor):** lists unapproved chunks with links. "Export draft anyway" needs a separate confirmation and marks the file as a draft. Broken tokens cannot be overridden.
- **Disk full or read-only file:** the job pauses at once and nothing is marked done.

### 3.20 Translator's notes
Short explanations of wordplay, customs and references for the reader of the saved book, in English and Chinese.
- **Only a person adds them.** iveq never writes one by itself and has no setting for it, because a reader cannot tell when a note is wrong. In the Editor view, a person marks words, chooses "Add footnote" and writes it. The words can be marked before or after pressing the button, or in the text field, where changes are saved first.
- **Selecting a passage waits until the mouse is released.** It hides the buttons of the passage before, so the page moved while words were being marked, and other words ended up marked. `e2e/footnotes.mjs` marks with a real mouse for this reason.
- "Draft with AI" asks the critic's model for a text (`draft.rs`). It goes into the empty field and nowhere else. The model may say that it knows nothing certain.
- Notes are in `translator_notes`, tied to the words. If these occur more than once in the passage, the number goes to the first place. If an edit removes them, the note is not exported and the editor says so.
- **Export:** a raised number (`noteref`) and a page of notes at the end (`footnote`), which many reading apps show in a small window, with links back and a line in the contents. In English the number follows the punctuation. It never stands inside another link, a contents label or a page title.
- **Reader view:** shows readings and numbers in the same places as the saved book (`export::Marks`). Pressing a number opens the note below the passage. Numbers start again in each chapter, while the saved book counts through all pages. Notes are added in the Editor view only.

---

## 5. Packaging and release

- **Windows x64 (primary target):** one NSIS `setup.exe` you can send to people, with per-user install and no admin rights. The WebView2 bootstrapper runs if WebView2 is missing, which needs internet access.
- **macOS (experimental since 0.9.1):** one DMG for Apple Silicon. Intel waits until someone asks, as there is no local model engine for it here. It has only an ad-hoc signature, which Apple Silicon needs to run anything and which names nobody. Without a paid Apple Developer account ($99/year) it cannot be notarized, so macOS blocks the first start. Notarization waits until there is real Mac demand. README, release notes and Help say that this version is much less tested.
- **Linux x64 (since 0.9.1):** AppImage, `.deb` and `.rpm`, built on Ubuntu 22.04 for the oldest practical glibc and WebKitGTK 4.1. ARM64 later.
- **Packages in CI:** after the tests, every system's packages are built and started once with `IVEQ_SELFTEST=1` (`scripts/try-linux.sh`, `scripts/try-mac.sh`). The Windows installer is not started.
- **CI on every change:** format, lint, Rust and UI tests on all three OSes, `cargo deny` for licenses and advisories, and a generated-types check.
- **Release:** version tag → builds (signed once a certificate exists) → draft GitHub release → smoke test on a clean Windows machine → manual publish.
- "Your books" says when there is a newer version, with the button, or a link for a copy that cannot replace itself. It asks GitHub at the start and once a day, and stays silent if that fails. A version can be skipped.
- **Updates:** one button downloads the new version, checks its signature, saves and closes everything, installs it and starts it. Nothing is downloaded before that, and it never happens during a translation or other paid work. `latest.json` on the latest release has one entry per kind of package; there is no beta channel. See `docs/superpowers/specs/2026-12-24-self-updating-design.md`.
- **Linux updates:** all three packages update themselves. `.deb` and `.rpm` ask for a password. Both are installed with one password prompt by `apt-get`, `dnf` or `zypper`, not by the updater, which asks again after a cancel; and iveq has no RPM signature, and `rpm` itself refuses such a package since RPM 6.
- **Updater signing key:** separate from OS signing. If it is lost, installed copies can never update again, so keep an offline backup from day one.
- **SmartScreen:** unsigned installers can trigger a warning, and Smart App Control blocks unknown unsigned apps with no per-app exception. Signing avoids the block, but a newly signed release can still show a warning until reputation builds. The build has a signing step that stays off until a certificate is configured. Publish a SHA-256 checksum so recipients can verify the file.
- **"Single double-clickable file":** true on Windows, apart from the possible warning above. An AppImage may first need marking as executable.

---

## 6. Risks and open questions

### 6.1 Edge cases with proposed defaults
- **Footnotes:** the marker is one void token. The note body is an ordinary paragraph.
- **Tables:** each cell is a paragraph. **Images:** void tokens. **Alt text:** translated as its own paragraph.
- **Ruby:** the LLM gets the base text, with the reading as a hint. The original is kept in `token_map`. Chinese books keep readings with a meaning of their own (3.19).
- **Code, MathML, SVG:** opaque, never translated. Text inside images is out of scope and reported at import.
- **Line breaks as paragraphs:** a block with three or more `<br>` is split into one paragraph per line.
- **Text files:** detect Shift_JIS, GB18030 and EUC-KR. Paragraph and chapter rules are adjustable in the import preview.
- **Changed lorebook entries:** affected chunks are marked stale, and the user is offered "Re-translate 12 affected chunks". Locked paragraphs stay as they are.
- **Translation memory:** v1 reuses exact repeats only. Fuzzy matching is deferred.

### 6.2 Main risks
- **Token damage by weaker models** is the biggest technical risk. M0 measures it before the format is frozen.
- **Consistency over long books** depends on timely term review and on summary quality.
- **Undetected mistranslations** are the accepted trade-off of Reader view. Mitigations are the automatic fix, the uncertain list, the notice and Editor view. F measures how many errors the critic misses.
- **Speed:** serial translation of a full novel may take hours. The UI must set that expectation.
- **WebKitGTK:** input methods, scrolling and AppImage behaviour vary by distribution. Tested from M0.
- **Provider drift:** models, prices and defaults change often. Capabilities are probed, and prices are data rather than code.
- **Copyright and privacy:** book text goes to the chosen provider. The wizard says so plainly and points to local models.

### 6.3 Milestones
**M0: Contracts and spikes** (sequential)
- Freeze `crates/types`, the schema, IPC types and token grammar.
- Spike 1: byte-span round trip on 20 varied EPUBs. Spike 2: token survival on three models. Spike 3: CodeMirror badges and Asian input on all three WebViews.
- *Done when:* spike results are written up and you approve any changes to this brief.

**M1: Headless pipeline** (A, B and C in parallel)
- *Done when:* a test program takes an EPUB to a translated EPUB against a mock provider, survives being killed at any point, and passes EPUBCheck with no new errors. TXT and HTML inputs also produce a valid EPUB.

**M2: Reader view** (D joins)
- Wizard, import, questions, full-book translation, reading, "Something's off", rename everywhere, automatic fixes, uncertain list, export.
- *Done when:* someone non-technical who cannot read the source language takes a whole short book from import to EPUB unaided, on a clean machine.

**M3: Editor view**
- Side-by-side workspace, token editing, QA highlights, comments, lorebook queue, summaries, bulk approval, cost display.
- *Done when:* every action in 2.6 works in the UI, and a 2,000-chapter book scrolls smoothly.
- *Measured* in Chromium with 82,000 passages: opens in 0.84 s, scrolls at 60 frames per second, and every action takes at most 0.21 s. A browser test goes from import to EPUB by keyboard alone. *Not verified:* typing with Asian keyboards on Windows, and speed in the Windows and Linux windows.

**M4: Release hardening**
- Windows installer and install guide, updater, accessibility pass, failure injection. No OS signing or notarization in v1.
- *Done when:* a Windows beta sent as a file installs on a clean PC and updates itself to a second beta. macOS and Linux builds launch and pass a smoke test.

### 6.4 Sub-agent workstreams
Each owns its folder. Changes to `crates/types` go through the orchestrator.

- **A. EPUB and tokenizer** (`crates/ingest`)
  - *Accept:* unmodified round trip is byte-identical; no token loss; malicious archives rejected.
  - *Tests:* property tests on token round trips, fuzzing, a corpus of public-domain and generated EPUBs, EPUBCheck in CI only.
- **B. SQLite and state** (`crates/store`)
  - *Accept:* no illegal state transitions; locked text cannot be overwritten; migrations work from every earlier version.
  - *Tests:* kill-during-write loops, simultaneous edit and job commit, migration fixtures.
- **C. LLM pipeline** (`crates/llm`, `crates/pipeline`)
  - *Accept:* every error in 3.7 follows its path; automatic fixes never run twice on a chunk or touch locked text; the prompt never exceeds its budget; cost matches the fixtures.
  - *Tests:* mock HTTP server with scripted failures, prompt snapshots, alias cases per language. Live tests are opt-in with your key and a spending cap.
- **D. Frontend** (`ui`)
  - *Accept:* the journeys in 4.2 and error states in 4.3 all work; keyboard-only review is possible.
  - *Tests:* components against a mock IPC layer, so D can start right after M0, plus end-to-end runs on Windows and Linux and a manual macOS checklist.
- **E. Desktop shell and release** (`src-tauri`, CI)
  - *Accept:* minimal permissions; keys never appear in logs, files or IPC replies; reproducible release steps.
  - *Tests:* permission audit, secret scan of logs, install and update on clean virtual machines. Starts in M0 with a Windows installer, so install problems show up early.
- **F. Quality evaluation** (`evals`, from M1)
  - *Accept:* a fixed sample for each of Japanese, Chinese and Korean, scored for token survival, term consistency and critic precision against human labels.

**Order:** M0 → A, B, C and E in parallel, with D on mock IPC → integration at M2 (Reader view) → D and C lead M3 (Editor view) → E leads M4.

---

## 7. Sources
- Tauri: [channels and events](https://v2.tauri.app/develop/calling-frontend/), [updater](https://v2.tauri.app/plugin/updater/), [Windows signing](https://v2.tauri.app/distribute/sign/windows/), [macOS signing](https://v2.tauri.app/distribute/sign/macos/), [AppImage](https://v2.tauri.app/distribute/appimage/)
- DeepSeek: [pricing](https://api-docs.deepseek.com/quick_start/pricing), [JSON mode](https://api-docs.deepseek.com/guides/json_mode), [strict tools](https://api-docs.deepseek.com/guides/tool_calls), [thinking mode](https://api-docs.deepseek.com/guides/thinking_mode), [caching](https://api-docs.deepseek.com/guides/kv_cache)
- OpenCode: [models, endpoints and privacy](https://opencode.ai/docs/zen/), [Go terms of use](https://opencode.ai/docs/go/)
- [Ollama context length](https://docs.ollama.com/context-length), [keyring-rs](https://github.com/open-source-cooperative/keyring-rs), [rbook](https://docs.rs/crate/rbook/latest), [Microsoft Artifact Signing](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart), [SQLite WAL](https://www.sqlite.org/wal.html)
- Crate versions and licenses: crates.io API. npm versions: npm registry.
