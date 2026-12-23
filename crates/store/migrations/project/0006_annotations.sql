-- What stands beside words of the translation: a second reading above them. The words
-- are kept as text, so an edit elsewhere in the passage does not move them.
CREATE TABLE annotations (
  id INTEGER PRIMARY KEY,
  paragraph_id TEXT NOT NULL REFERENCES paragraphs(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK (kind IN ('ruby')),
  source TEXT,                               -- the words in the original it comes from
  words TEXT NOT NULL,
  body TEXT NOT NULL,
  origin TEXT NOT NULL CHECK (origin IN ('llm','human')),
  removed INTEGER NOT NULL DEFAULT 0 CHECK (removed IN (0,1)),  -- by a person, so it is not made again
  created_at TEXT NOT NULL
) STRICT;
CREATE INDEX ix_annotations ON annotations(paragraph_id, id);

-- Passages whose readings the model has seen, and for which text.
CREATE TABLE readings_checked (
  paragraph_id TEXT PRIMARY KEY REFERENCES paragraphs(id) ON DELETE CASCADE,
  revision INTEGER NOT NULL
) STRICT;
