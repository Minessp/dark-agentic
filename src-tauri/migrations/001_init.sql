CREATE TABLE channels (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  youtube_channel_id TEXT UNIQUE,
  handle TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE molds (
  id INTEGER PRIMARY KEY,
  channel_id INTEGER REFERENCES channels(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  niche TEXT NOT NULL DEFAULT '',
  language TEXT NOT NULL DEFAULT 'pt-BR',
  tone TEXT NOT NULL DEFAULT '',
  voice TEXT NOT NULL DEFAULT '',
  format TEXT NOT NULL DEFAULT 'both' CHECK (format IN ('long', 'short', 'both')),
  style TEXT NOT NULL DEFAULT 'dinamico',
  base_prompt TEXT NOT NULL DEFAULT '',
  title_rules TEXT NOT NULL DEFAULT '',
  thumb_rules TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE ideas (
  id INTEGER PRIMARY KEY,
  niche TEXT NOT NULL,
  video_id TEXT NOT NULL UNIQUE,
  title TEXT NOT NULL,
  channel_title TEXT NOT NULL DEFAULT '',
  views INTEGER NOT NULL DEFAULT 0,
  outlier_x REAL,
  published_at TEXT,
  found_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE videos (
  id INTEGER PRIMARY KEY,
  mold_id INTEGER REFERENCES molds(id) ON DELETE SET NULL,
  idea_id INTEGER REFERENCES ideas(id) ON DELETE SET NULL,
  format TEXT NOT NULL CHECK (format IN ('long', 'short')),
  status TEXT NOT NULL DEFAULT 'idea' CHECK (status IN
    ('idea', 'script', 'voice', 'visuals', 'render', 'thumb', 'ready', 'scheduled', 'published', 'failed')),
  title TEXT,
  description TEXT,
  tags TEXT NOT NULL DEFAULT '[]',
  script TEXT,
  artifacts TEXT NOT NULL DEFAULT '{}',
  error TEXT,
  youtube_video_id TEXT,
  publish_at TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX videos_status ON videos(status);

CREATE TABLE jobs (
  id INTEGER PRIMARY KEY,
  video_id INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
  step TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'queued' CHECK (status IN ('queued', 'running', 'done', 'failed')),
  attempts INTEGER NOT NULL DEFAULT 0,
  log TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX jobs_status ON jobs(status);

CREATE TABLE analytics_daily (
  channel_id INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
  day TEXT NOT NULL,
  views INTEGER NOT NULL DEFAULT 0,
  subscribers_gained INTEGER NOT NULL DEFAULT 0,
  watch_minutes INTEGER NOT NULL DEFAULT 0,
  revenue REAL NOT NULL DEFAULT 0,
  PRIMARY KEY (channel_id, day)
);

CREATE TABLE providers (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL CHECK (kind IN ('llm', 'tts', 'image', 'visual')),
  enabled INTEGER NOT NULL DEFAULT 1,
  config TEXT NOT NULL DEFAULT '{}'
);

CREATE TABLE settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
