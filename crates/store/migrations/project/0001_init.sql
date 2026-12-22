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
