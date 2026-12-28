-- The task whose left steps waited for the owner's word as they wrote this. It is their word on those until the end
-- of the turn, also when the bot is at another answer first. Null for any other turn.
ALTER TABLE turns ADD COLUMN word_of INTEGER REFERENCES tasks (ord) ON DELETE SET NULL;

-- Until now that was any turn after `left_ord`, while no other answer was at work.
UPDATE turns SET word_of = (
  SELECT tasks.ord FROM tasks LEFT JOIN turns AS answer ON answer.ord = tasks.turn
  WHERE tasks.bot_id = turns.bot_id AND tasks.channel_id = turns.channel_id AND tasks.ended_seq IS NULL
    AND tasks.left_ord > 0 AND turns.ord > tasks.left_ord AND turns.attempt = 1
    AND (tasks.wait = 'steps'
      -- The bot is at an answer. What the owner wrote before it began is one too.
      OR (answer.ord > tasks.left_ord AND answer.attempt = 1 AND answer.since_ord >=
        (SELECT messages.ord FROM messages WHERE messages.message_id = turns.message_id))));
ALTER TABLE tasks DROP COLUMN left_ord;
