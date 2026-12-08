-- Persistent agent conversations. `session` is the CLI's own conversation id (per provider).
CREATE TABLE chats (
  id INTEGER PRIMARY KEY,
  title TEXT NOT NULL DEFAULT 'Nova conversa',
  provider TEXT NOT NULL,
  model TEXT,
  session TEXT,
  updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- queued = 1: user message waiting for the next turn (typed while the agent was busy).
CREATE TABLE chat_messages (
  id INTEGER PRIMARY KEY,
  chat_id INTEGER NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
  role TEXT NOT NULL CHECK (role IN ('user', 'ai')),
  text TEXT NOT NULL DEFAULT '',
  tools TEXT NOT NULL DEFAULT '[]',
  files TEXT NOT NULL DEFAULT '[]',
  error TEXT,
  queued INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX chat_messages_by_chat ON chat_messages(chat_id, id);
