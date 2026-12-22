-- Why a message a bot was writing failed, as the contract names it. Null in every other message,
-- and in one that failed before this version.
ALTER TABLE messages ADD COLUMN failure TEXT;

-- What a bot does, in a word or two of its owner's. Null when the owner gave none.
ALTER TABLE bots ADD COLUMN job TEXT;

-- From here on a request keeps its summary once it ended, with its kind and its place among the
-- messages. Null in one that ended before this version, unless the event that opened it is still
-- kept: then it comes back from there, and its kind is read from its title, which had one text a
-- kind.
UPDATE requests SET summary = (
  SELECT event -> '$.request' FROM events
  WHERE seq = requests.opened_seq AND event ->> '$.type' = 'botRequestOpened'
    AND event ->> '$.request.requestId' = requests.request_id
) WHERE summary IS NULL;
UPDATE requests SET summary = json_set(summary, '$.kind', request ->> '$.detail.kind')
  WHERE request IS NOT NULL;
UPDATE requests SET summary = json_set(summary, '$.kind', CASE summary ->> '$.title'
  WHEN 'May I run this command?' THEN 'runCommand'
  WHEN 'May I read these files?' THEN 'readFiles'
  WHEN 'May I change these files?' THEN 'changeFiles'
  WHEN 'May an app act for you?' THEN 'appPermission'
  WHEN 'May I reach a connected app?' THEN 'appAccess'
  WHEN 'Questions for you' THEN 'questions'
END) WHERE request IS NULL AND summary ->> '$.title' IN (
  'May I run this command?', 'May I read these files?', 'May I change these files?',
  'May an app act for you?', 'May I reach a connected app?', 'Questions for you');
-- The channel's newest message when the bot asked, by the time of both.
UPDATE requests SET summary = json_set(summary, '$.place', json_object('after', (
  SELECT message_id FROM messages
  WHERE channel_id = requests.channel_id
    AND julianday(sent_at) <= julianday(requests.summary ->> '$.openedAt')
  ORDER BY ord DESC LIMIT 1
))) WHERE summary IS NOT NULL;

CREATE INDEX requests_ended ON requests (channel_id, ord)
  WHERE resolution IS NOT NULL AND summary IS NOT NULL;
