-- Allows the kind 'opencode_go': an OpenCode Go subscription.
CREATE TABLE provider_configs_new (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('opencode','deepseek','openai_compatible','ollama','hosted_proxy','local','opencode_go')),
  base_url TEXT NOT NULL,
  key_ref TEXT,                              -- keyring lookup name, never the key
  capabilities TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(capabilities)),
  max_concurrency INTEGER NOT NULL DEFAULT 2,
  created_at TEXT NOT NULL
) STRICT;
INSERT INTO provider_configs_new SELECT * FROM provider_configs;
DROP TABLE provider_configs;
ALTER TABLE provider_configs_new RENAME TO provider_configs;
