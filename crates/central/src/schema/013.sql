-- A bot's work on what the owner wrote, until the service heard how it ended: one row for each message and each
-- bot it went to, and one for each new try of a task. Kept only by a service whose engine tells of turns.
CREATE TABLE turns (
  ord        INTEGER PRIMARY KEY AUTOINCREMENT,
  bot_id     TEXT    NOT NULL REFERENCES bots (bot_id),
  channel_id TEXT    NOT NULL REFERENCES channels (channel_id),
  message_id TEXT    NOT NULL,
  attempt    INTEGER NOT NULL,
  -- The engine said that the bot began it.
  began      INTEGER NOT NULL DEFAULT FALSE CHECK (began IN (FALSE, TRUE)),
  -- The newest message there was as it began. Null until then, and when the service heard of that only later.
  since_ord  INTEGER CHECK (since_ord IS NULL OR began),
  -- The owner paused the bot while it was at this, or had something of it changed, for which the computer may stop it.
  -- That it then ends is no fault of anybody's.
  paused     INTEGER NOT NULL DEFAULT FALSE CHECK (paused IN (FALSE, TRUE)),
  -- The try after it was announced. A turn can be cut, go on by itself, and be cut again: that is one try still.
  counted    INTEGER NOT NULL DEFAULT FALSE CHECK (counted IN (FALSE, TRUE)),
  -- When its wait at the usage limit is over, by the space's age. It begins once.
  hour       INTEGER,
  UNIQUE (bot_id, message_id, attempt)
) STRICT;
CREATE INDEX turns_by_channel ON turns (bot_id, channel_id, ord);

CREATE TABLE tasks (
  ord         INTEGER PRIMARY KEY AUTOINCREMENT,
  task_id     TEXT    NOT NULL UNIQUE,
  bot_id      TEXT    NOT NULL REFERENCES bots (bot_id),
  channel_id  TEXT    NOT NULL REFERENCES channels (channel_id),
  -- The message that began it.
  message_ord INTEGER NOT NULL REFERENCES messages (ord),
  title       TEXT    NOT NULL,
  -- The contract's list of steps, its state, and its outcome.
  steps       TEXT    NOT NULL,
  state       TEXT    NOT NULL,
  since       TEXT    NOT NULL,
  resumed_at  TEXT,
  outcome     TEXT,
  -- The try the owner sees, which not every new turn is.
  attempt     INTEGER NOT NULL,
  -- The last `turns.attempt` given for its message. Only grows, so none is used twice.
  turns       INTEGER NOT NULL,
  -- The turn that does it now, or that is to. Also one that was cut or ended at the usage limit: the
  -- engine may go on with it.
  turn        INTEGER REFERENCES turns (ord) ON DELETE SET NULL,
  -- What it waits for: the time of its next try, the usage limit, the computer, or the owner's word on the steps
  -- that were left.
  wait        TEXT    CHECK (wait IN ('try', 'limit', 'away', 'steps')),
  -- When there may be a new try, by the space's age.
  due         INTEGER,
  -- The last of `turns` there was as the bot left steps. A later one is the owner's word on those.
  left_ord    INTEGER NOT NULL DEFAULT 0,
  -- The event that ended it.
  ended_seq   INTEGER,
  CHECK ((ended_seq IS NULL) = (outcome IS NULL))
) STRICT;
CREATE UNIQUE INDEX tasks_open ON tasks (bot_id, channel_id) WHERE ended_seq IS NULL;
CREATE INDEX tasks_due ON tasks (due) WHERE due IS NOT NULL;
CREATE INDEX tasks_ended ON tasks (ended_seq) WHERE ended_seq IS NOT NULL;
CREATE INDEX tasks_by_message ON tasks (message_ord);
CREATE INDEX tasks_by_turn ON tasks (turn) WHERE turn IS NOT NULL;
