-- A channel the owner removed is out of the app from that moment. Its rows go after that, in pieces.
ALTER TABLE channels ADD COLUMN gone INTEGER NOT NULL DEFAULT FALSE CHECK (gone IN (FALSE, TRUE));
CREATE INDEX channels_gone ON channels (ord) WHERE gone;
DROP VIEW live_channels;
CREATE VIEW live_channels AS
  SELECT * FROM channels WHERE NOT gone AND channel_id NOT IN (SELECT channel_id FROM removed_bots);

-- The event up to which a bot heard its channel. What was said there before it came is not for it.
ALTER TABLE channel_bots ADD COLUMN heard INTEGER NOT NULL DEFAULT 0;
UPDATE channel_bots SET heard = (SELECT seq FROM space);
-- The channel's newest message when the bot came, by its `ord`: one can begin before that and end after.
ALTER TABLE channel_bots ADD COLUMN came INTEGER NOT NULL DEFAULT 0;
CREATE INDEX messages_heard ON messages (channel_id, ended_seq);

-- The owner's messages are whole from the start. Those of before this step are older than all that is not heard.
UPDATE messages SET ended_seq = 0 WHERE bot_id IS NULL;

-- An answer says in which conversation the bot asked.
UPDATE deliveries SET body = json_set(body, '$.Answer.channel', (
  SELECT channel_id FROM requests
  WHERE requests.bot_id = deliveries.bot_id AND key = json_extract(deliveries.body, '$.Answer.request')))
WHERE json_type(body, '$.Answer') IS NOT NULL;
