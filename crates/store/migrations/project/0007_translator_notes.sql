-- Notes for the reader of the book. A person adds each one; nothing makes them alone.
CREATE TABLE translator_notes (
  id INTEGER PRIMARY KEY,
  paragraph_id TEXT NOT NULL REFERENCES paragraphs(id) ON DELETE CASCADE,
  words TEXT NOT NULL,                       -- of the translation, where the number goes
  body TEXT NOT NULL,
  created_at TEXT NOT NULL
) STRICT;
CREATE INDEX ix_translator_notes ON translator_notes(paragraph_id, id);
