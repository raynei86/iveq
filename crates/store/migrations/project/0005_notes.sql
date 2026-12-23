-- What the model wrote about the book, in another language for the person who reads
-- it. Only for display: prompts always use the original.
CREATE TABLE note_translations (
  hash TEXT NOT NULL,                        -- of the original text
  lang TEXT NOT NULL,
  body TEXT NOT NULL,
  created_at TEXT NOT NULL,
  PRIMARY KEY (hash, lang)
) STRICT;
