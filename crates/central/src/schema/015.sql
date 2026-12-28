-- The task it is for: one whose left steps waited for the owner's word as they wrote this, or whose new try it is. It is
-- that until its end, also when the bot is at another one first. Null for any other turn.
ALTER TABLE turns ADD COLUMN for_task INTEGER REFERENCES tasks (ord) ON DELETE SET NULL;
-- When the bot last came to it, by the engine's clock, which orders the turns of a bot in a channel. Null when the
-- engine did not say. Two can have the same.
ALTER TABLE turns ADD COLUMN place INTEGER;
-- The engine holds it at the usage limit, and goes on with it by itself.
ALTER TABLE turns ADD COLUMN rests INTEGER NOT NULL DEFAULT FALSE CHECK (rests IN (FALSE, TRUE));
-- The latest place of the turns that had the task, and that of the work in which the bot gave its steps. What is older
-- than these takes neither, however late the service hears of it.
ALTER TABLE tasks ADD COLUMN place INTEGER;
ALTER TABLE tasks ADD COLUMN steps_place INTEGER;

-- Until now any turn was the owner's word after `left_ord`, while no other answer was at work.
UPDATE turns SET for_task = (
  SELECT tasks.ord FROM tasks LEFT JOIN turns AS answer ON answer.ord = tasks.turn
  WHERE tasks.bot_id = turns.bot_id AND tasks.channel_id = turns.channel_id AND tasks.ended_seq IS NULL
    AND tasks.left_ord > 0 AND turns.ord > tasks.left_ord AND turns.attempt = 1
    AND (tasks.wait = 'steps'
      -- The bot is at an answer. What the owner wrote before it began is one too.
      OR (answer.ord > tasks.left_ord AND answer.attempt = 1 AND answer.since_ord >=
        (SELECT messages.ord FROM messages WHERE messages.message_id = turns.message_id))));
UPDATE turns SET for_task = (SELECT ord FROM tasks WHERE turn = turns.ord AND ended_seq IS NULL) WHERE attempt > 1;
ALTER TABLE tasks DROP COLUMN left_ord;
