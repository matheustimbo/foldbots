-- The files that stand in the messages of bots. A row and the words that stand for its file are written in one
-- transaction, and the bytes and `ready` in another, so no crash leaves one without the other.
CREATE TABLE files (
  -- The order of the text, within one message.
  ord         INTEGER PRIMARY KEY AUTOINCREMENT,
  file_id     TEXT    NOT NULL UNIQUE,
  message_ord INTEGER NOT NULL REFERENCES messages (ord) ON DELETE CASCADE,
  -- The words that stand for it, in code points of the message.
  at          INTEGER NOT NULL,
  length      INTEGER NOT NULL,
  -- What the engine finds it by, in its own words. Kept until it came, or cannot be had.
  source      TEXT,
  -- When the bot named it, by the space's age.
  since       INTEGER NOT NULL,
  state       TEXT    NOT NULL CHECK (state IN ('coming', 'ready', 'missing')),
  -- The contract's picture, and its reason for what is missing.
  picture     TEXT,
  missing     TEXT,
  CHECK ((state = 'coming') = (source IS NOT NULL)),
  CHECK ((state = 'ready') = (picture IS NOT NULL)),
  CHECK ((state = 'missing') = (missing IS NOT NULL))
) STRICT;
CREATE INDEX files_by_message ON files (message_ord, ord);
CREATE INDEX files_coming ON files (since) WHERE state = 'coming';

-- Apart, so that whoever reads of a file does not read past its bytes.
CREATE TABLE file_bytes (
  ord   INTEGER PRIMARY KEY REFERENCES files (ord) ON DELETE CASCADE,
  size  INTEGER NOT NULL,
  bytes BLOB    NOT NULL
) STRICT;
