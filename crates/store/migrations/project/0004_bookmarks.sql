-- Passages a person wants to come back to. They say nothing about the text.
CREATE TABLE bookmarks (
  paragraph_id TEXT PRIMARY KEY REFERENCES paragraphs(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL
) STRICT, WITHOUT ROWID;
