-- The owner paused it. What its engine says of it stays in `activity`, which no client sees meanwhile.
ALTER TABLE bots ADD COLUMN paused INTEGER NOT NULL DEFAULT FALSE CHECK (paused IN (FALSE, TRUE));

-- The computer has nothing of it any more, now that it was removed.
ALTER TABLE app_bots ADD COLUMN let_go INTEGER NOT NULL DEFAULT FALSE CHECK (let_go IN (FALSE, TRUE));

-- The bots the owner removed, by `bots.removed_at` alone, each with its own conversation, which nobody writes in
-- any more: the one channel it is still in. `ord` is the order they left in.
CREATE VIEW removed_bots AS
  SELECT removed_seq AS ord, bot_id, channel_id, space_id, removed_at
  FROM bots JOIN (SELECT bot_id, channel_id FROM channel_bots) USING (bot_id)
  WHERE removed_at IS NOT NULL;

-- The bots of the owner's spaces, and the conversations: what every command and the state mean by them.
CREATE VIEW live_bots AS
  SELECT * FROM bots WHERE removed_at IS NULL;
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
