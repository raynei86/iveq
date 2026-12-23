-- What a person asked the model about a passage, and what it said.
CREATE TABLE passage_questions (
  id INTEGER PRIMARY KEY,
  paragraph_id TEXT NOT NULL REFERENCES paragraphs(id) ON DELETE CASCADE,
  marked TEXT,                               -- the words it was about, or the whole passage
  question TEXT NOT NULL,
  answer TEXT NOT NULL,
  suggestion TEXT,                           -- tokenized
  translation TEXT,                          -- the text the answer is about, tokenized
  created_at TEXT NOT NULL
) STRICT;
CREATE INDEX ix_passage_questions ON passage_questions(paragraph_id, id);
