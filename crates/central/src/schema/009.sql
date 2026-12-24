-- The owner's spaces. The first is the one with the lowest `ord`, of those there are. Its name is here alone.
CREATE TABLE spaces (
  ord      INTEGER PRIMARY KEY,
  space_id TEXT    NOT NULL UNIQUE,
  name     TEXT    NOT NULL
) STRICT;
INSERT INTO spaces (space_id, name) SELECT space_id, name FROM space;

-- Each bot and each channel is in one space. SQLite adds no column that is NOT NULL and refers to another
-- table, so a null here is a damaged file, and reading it fails.
ALTER TABLE bots ADD COLUMN space_id TEXT REFERENCES spaces (space_id);
UPDATE bots SET space_id = (SELECT space_id FROM space);
ALTER TABLE channels ADD COLUMN space_id TEXT REFERENCES spaces (space_id);
UPDATE channels SET space_id = (SELECT space_id FROM space);

-- When the owner removed the bot: the `seq` of the event that told of it, which is the order they left in, and
-- the time to show. A time as text does not sort, and a clock can be set back. The bot's row stays, because its
-- messages name it, and so does its own conversation, the one channel it is still in.
ALTER TABLE bots ADD COLUMN removed_seq INTEGER;
ALTER TABLE bots ADD COLUMN removed_at TEXT CHECK ((removed_at IS NULL) = (removed_seq IS NULL));

-- What is said in one place alone.
ALTER TABLE space DROP COLUMN space_id;
ALTER TABLE space DROP COLUMN name;
ALTER TABLE app_bots DROP COLUMN space_id;

CREATE TRIGGER channel_bots_of_one_space BEFORE INSERT ON channel_bots
WHEN (SELECT space_id FROM bots WHERE bot_id = NEW.bot_id)
  IS NOT (SELECT space_id FROM channels WHERE channel_id = NEW.channel_id)
BEGIN
  SELECT RAISE(ABORT, 'a bot of another space');
END;
