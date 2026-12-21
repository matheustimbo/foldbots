-- How long the space has been served, in milliseconds, over every run of the service. Ages are
-- counted by it, not by the wall clock, which someone may set.
ALTER TABLE space ADD COLUMN age INTEGER NOT NULL DEFAULT 0;

-- `commands.at` and `clients.last_seen` are ages of the space from here on. What was remembered is
-- remembered as if it came now. A read is no longer remembered.
DELETE FROM commands WHERE outcome = 'read';
UPDATE commands SET at = 0;
UPDATE clients SET last_seen = 0,
  remembered = (SELECT count(*) FROM commands WHERE client_id = clients.client_id);

-- What the state shows of a request that waits, as the contract writes it, so that reading the
-- state does not read every request whole. Null once it ended.
ALTER TABLE requests ADD COLUMN summary TEXT;
UPDATE requests SET summary = json_object(
  'requestId', request ->> '$.requestId',
  'botId',     request ->> '$.botId',
  'channelId', request ->> '$.channelId',
  'openedAt',  request ->> '$.openedAt',
  'title',     request ->> '$.title',
  'summary',   request ->> '$.summary'
) WHERE request IS NOT NULL;
