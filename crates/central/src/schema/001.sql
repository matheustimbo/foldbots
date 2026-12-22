-- Times are milliseconds since 1970. Text the contract types as an id, a name, or a detail is
-- checked before it is written, and read back through the same types.

-- The space, one row.
CREATE TABLE space (
  id            INTEGER PRIMARY KEY CHECK (id = 1),
  name          TEXT    NOT NULL,
  owner         TEXT    NOT NULL,
  machine       TEXT    NOT NULL,
  -- The key approval tokens are made with. It never leaves the store.
  secret        BLOB    NOT NULL,
  -- The last `seq` given to an event. It only grows, whatever the event log still holds.
  seq           INTEGER NOT NULL,
  -- When a client was last connected, and the last event then. The away notice counts from it.
  last_here     INTEGER,
  last_here_seq INTEGER NOT NULL DEFAULT 0,
  -- The away notice, as the contract writes it.
  away          TEXT
) STRICT;

CREATE TABLE bots (
  ord      INTEGER PRIMARY KEY,
  bot_id   TEXT    NOT NULL UNIQUE,
  name     TEXT    NOT NULL,
  role     TEXT    NOT NULL,
  look     TEXT    NOT NULL,
  pinned   INTEGER NOT NULL,
  activity TEXT    NOT NULL
) STRICT;

CREATE TABLE channels (
  ord        INTEGER PRIMARY KEY,
  channel_id TEXT    NOT NULL UNIQUE,
  name       TEXT,
  -- The read marker: a message's `ord`, 0 when nothing was read.
  read_ord   INTEGER NOT NULL DEFAULT 0,
  -- Messages from bots, not being written, after the marker.
  unread     INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE channel_bots (
  channel_id TEXT    NOT NULL REFERENCES channels (channel_id),
  ord        INTEGER NOT NULL,
  bot_id     TEXT    NOT NULL REFERENCES bots (bot_id),
  PRIMARY KEY (channel_id, ord),
  UNIQUE (channel_id, bot_id)
) STRICT, WITHOUT ROWID;

-- `ord` is a message's place in its channel, and what a page's cursor stands for.
CREATE TABLE messages (
  ord        INTEGER PRIMARY KEY AUTOINCREMENT,
  message_id TEXT    NOT NULL UNIQUE,
  channel_id TEXT    NOT NULL REFERENCES channels (channel_id),
  -- The bot that wrote it, or null for the owner.
  bot_id     TEXT    REFERENCES bots (bot_id),
  sent_at    TEXT    NOT NULL,
  text       TEXT    NOT NULL,
  -- In code points.
  length     INTEGER NOT NULL,
  state      TEXT    NOT NULL CHECK (state IN ('writing', 'complete', 'failed')),
  command_id TEXT,
  -- The event that ended it. Null while it is being written.
  ended_seq  INTEGER
) STRICT;
CREATE INDEX messages_by_channel ON messages (channel_id, ord);
CREATE INDEX messages_ended ON messages (ended_seq) WHERE bot_id IS NOT NULL;

-- What a bot writes under one key: one message, or several when it is longer than one holds.
CREATE TABLE writings (
  bot_id      TEXT    NOT NULL REFERENCES bots (bot_id),
  key         TEXT    NOT NULL,
  -- The message being written, or the last one.
  message_ord INTEGER NOT NULL REFERENCES messages (ord),
  -- Code points in the messages before it, and how many messages there are.
  before      INTEGER NOT NULL,
  parts       INTEGER NOT NULL,
  -- When its last piece arrived. Null once it ended.
  touched     INTEGER,
  PRIMARY KEY (bot_id, key)
) STRICT, WITHOUT ROWID;
CREATE INDEX writings_open ON writings (touched) WHERE touched IS NOT NULL;

CREATE TABLE requests (
  ord         INTEGER PRIMARY KEY AUTOINCREMENT,
  request_id  TEXT    NOT NULL UNIQUE,
  bot_id      TEXT    NOT NULL REFERENCES bots (bot_id),
  key         TEXT    NOT NULL,
  channel_id  TEXT    NOT NULL REFERENCES channels (channel_id),
  opened_seq  INTEGER NOT NULL,
  -- SHA-256 of what was asked, to tell a repeated report from another request under its key.
  digest      BLOB    NOT NULL,
  -- The whole request as the contract writes it. Null once it ended: nothing reads it again.
  request     TEXT,
  -- How it ended, as the contract writes it. Null while it waits.
  resolution  TEXT,
  UNIQUE (bot_id, key),
  CHECK ((request IS NULL) = (resolution IS NOT NULL))
) STRICT;
CREATE INDEX requests_open ON requests (ord) WHERE resolution IS NULL;
CREATE INDEX requests_opened ON requests (opened_seq);

CREATE TABLE clients (
  client_id TEXT    PRIMARY KEY,
  -- SHA-256 of the key the client proves itself with.
  key_hash  BLOB    NOT NULL UNIQUE,
  last_seen INTEGER NOT NULL,
  -- How many of its commands are in `commands`.
  remembered INTEGER NOT NULL DEFAULT 0
) STRICT, WITHOUT ROWID;

-- The commands each client sent, for as long as the service remembers them.
CREATE TABLE commands (
  client_id  TEXT    NOT NULL REFERENCES clients (client_id) ON DELETE CASCADE,
  command_id TEXT    NOT NULL,
  digest     BLOB    NOT NULL,
  -- `accepted`, `read`, or the reason it was rejected.
  outcome    TEXT    NOT NULL,
  at         INTEGER NOT NULL,
  PRIMARY KEY (client_id, command_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX commands_by_age ON commands (at);

-- What the owner did that a bot's engine has not confirmed yet.
CREATE TABLE deliveries (
  id     INTEGER PRIMARY KEY AUTOINCREMENT,
  bot_id TEXT    NOT NULL REFERENCES bots (bot_id),
  body   TEXT    NOT NULL
) STRICT;
CREATE INDEX deliveries_by_bot ON deliveries (bot_id, id);

-- The newest events of the space's history.
CREATE TABLE events (
  seq   INTEGER PRIMARY KEY,
  at    TEXT NOT NULL,
  event TEXT NOT NULL
) STRICT;
