-- The owner paused it. What its engine says of it stays in `activity`, which no client sees meanwhile.
ALTER TABLE bots ADD COLUMN paused INTEGER NOT NULL DEFAULT FALSE CHECK (paused IN (FALSE, TRUE));

-- The bots the owner removed, in that order. The rows of each stay where they are, with all it wrote.
CREATE TABLE removed_bots (
  ord INTEGER PRIMARY KEY AUTOINCREMENT,
  bot_id TEXT NOT NULL UNIQUE REFERENCES bots(bot_id),
  -- Its own conversation, which nobody writes in any more.
  channel_id TEXT NOT NULL UNIQUE REFERENCES channels(channel_id),
  at TEXT NOT NULL,
  -- The computer has nothing of it any more.
  let_go INTEGER NOT NULL DEFAULT FALSE CHECK (let_go IN (FALSE, TRUE))
) STRICT;

-- The bots of the space, and its conversations: what every command and the state mean by them.
CREATE VIEW live_bots AS
  SELECT * FROM bots WHERE bot_id NOT IN (SELECT bot_id FROM removed_bots);
CREATE VIEW live_channels AS
  SELECT * FROM channels WHERE channel_id NOT IN (SELECT channel_id FROM removed_bots);

-- What the computer is asked to do with a bot of the space, or is about to be: one thing at a time of each.
-- It outlives the device that asked, so it does not refer to it.
CREATE TABLE changes (
  ord INTEGER PRIMARY KEY AUTOINCREMENT,
  bot_id TEXT NOT NULL UNIQUE REFERENCES bots(bot_id),
  client_id TEXT NOT NULL,
  command_id TEXT NOT NULL,
  -- The contract's `editBot` or `removeBot`, as it came.
  command TEXT NOT NULL,
  -- The owner was told that nothing changed, and the computer is yet to go back to how it was.
  off INTEGER NOT NULL DEFAULT FALSE CHECK (off IN (FALSE, TRUE))
) STRICT;
