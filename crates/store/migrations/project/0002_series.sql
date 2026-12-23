-- Earlier volumes in English, and what was learned from them.
CREATE TABLE series_volumes (
  ordinal INTEGER PRIMARY KEY,               -- in reading order, from 1
  title TEXT NOT NULL
) STRICT;

CREATE TABLE series_parts (
  volume INTEGER NOT NULL REFERENCES series_volumes(ordinal) ON DELETE CASCADE,
  ordinal INTEGER NOT NULL,
  body TEXT NOT NULL,
  PRIMARY KEY (volume, ordinal)
) STRICT;

-- The reply to each finished request, so a stopped run repeats nothing.
CREATE TABLE series_steps (
  step TEXT PRIMARY KEY,
  reply TEXT NOT NULL CHECK (json_valid(reply))
) STRICT;

-- How a proposed name was found. The entry itself waits in the lorebook.
CREATE TABLE series_matches (
  entry_id TEXT PRIMARY KEY REFERENCES lorebook_entries(id) ON DELETE CASCADE,
  sure INTEGER NOT NULL CHECK (sure IN (0,1)),
  options TEXT NOT NULL CHECK (json_valid(options))
) STRICT;
