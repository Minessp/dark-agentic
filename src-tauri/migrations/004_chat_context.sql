-- Track latest model context size per chat so the UI can warn and offer compaction.
ALTER TABLE chats ADD COLUMN context_tokens INTEGER NOT NULL DEFAULT 0;
