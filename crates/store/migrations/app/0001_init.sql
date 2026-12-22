CREATE TABLE provider_configs (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('opencode','deepseek','openai_compatible','ollama','hosted_proxy')),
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
