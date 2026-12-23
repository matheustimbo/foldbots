-- Bots the owner makes from the app, beside those written by hand in the configuration.

-- Its id for the clients. The contract has a list of spaces, and this store holds the first alone.
ALTER TABLE space ADD COLUMN space_id TEXT;
UPDATE space SET space_id = 'sp_' || lower(hex(randomblob(16)));

-- What the service owns of a bot made from the app, beside its row in `bots`. One written by hand has none.
CREATE TABLE app_bots (
  bot_id TEXT PRIMARY KEY REFERENCES bots(bot_id) ON DELETE CASCADE,
  space_id TEXT NOT NULL,
  -- Which places of the bot are meant, for the computer: a new folder is a new generation.
  generation INTEGER NOT NULL,
  -- From the owner's home on, to show. Never the real path.
  folder TEXT NOT NULL,
  -- The contract's words.
  acts TEXT NOT NULL,
  publishes TEXT NOT NULL,
  strength TEXT NOT NULL
) STRICT;

-- A bot the computer was asked to make, or is about to be, and that is not one yet. It outlives the device
-- that asked, so it names it and does not refer to it.
CREATE TABLE wishes (
  ord INTEGER PRIMARY KEY AUTOINCREMENT,
  bot_id TEXT NOT NULL UNIQUE,
  generation INTEGER NOT NULL,
  client_id TEXT NOT NULL,
  device_name TEXT NOT NULL,
  command_id TEXT NOT NULL,
  -- The contract's `makeBot`, as it came.
  command TEXT NOT NULL,
  -- The owner was told that nothing changed, and the computer is yet to take back what it did.
  off INTEGER NOT NULL DEFAULT FALSE CHECK (off IN (FALSE, TRUE))
) STRICT;

-- The answer to a command whose word in `commands` does not say all of it, for a resend.
CREATE TABLE answers (
  client_id TEXT NOT NULL,
  command_id TEXT NOT NULL,
  reply TEXT NOT NULL,
  PRIMARY KEY (client_id, command_id),
  FOREIGN KEY (client_id, command_id) REFERENCES commands(client_id, command_id) ON DELETE CASCADE
) STRICT;

-- The notices that a device put a bot in a folder that existed, until another dismisses each. They outlive
-- the bot and the device: neither is referred to.
CREATE TABLE notices (
  ord INTEGER PRIMARY KEY AUTOINCREMENT,
  notice_id TEXT NOT NULL UNIQUE,
  bot_id TEXT NOT NULL,
  client_id TEXT NOT NULL,
  device_name TEXT NOT NULL,
  folder_name TEXT NOT NULL,
  at TEXT NOT NULL
) STRICT;
CREATE INDEX notices_of_a_bot ON notices (bot_id, ord);
