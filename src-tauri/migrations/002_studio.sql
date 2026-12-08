-- Encrypted values (Windows DPAPI, current user). Keys: google_client_secret, pexels_key,
-- yt_refresh:<channel id>, vault:<channel id>.
CREATE TABLE secrets (
  key TEXT PRIMARY KEY,
  blob BLOB NOT NULL
);

-- Channel identity produced by the studio: description, keywords, palette, tagline (JSON).
ALTER TABLE channels ADD COLUMN identity TEXT NOT NULL DEFAULT '{}';
ALTER TABLE channels ADD COLUMN subscribers INTEGER;

ALTER TABLE videos ADD COLUMN channel_id INTEGER REFERENCES channels(id) ON DELETE SET NULL;
ALTER TABLE videos ADD COLUMN progress TEXT NOT NULL DEFAULT '';
