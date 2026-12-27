-- A routine: what a bot does by itself at the times the owner chose. All times here are of the wall clock, in
-- milliseconds since 1970: a time of the day is one of that clock, and not of the space's age.
CREATE TABLE routines (
  ord        INTEGER PRIMARY KEY AUTOINCREMENT,
  routine_id TEXT    NOT NULL UNIQUE,
  revision   INTEGER NOT NULL,
  name       TEXT    NOT NULL,
  text       TEXT    NOT NULL,
  bot_id     TEXT    NOT NULL REFERENCES bots (bot_id),
  -- No reference: the channel can be removed, and the routine stays without a place.
  channel_id TEXT    NOT NULL,
  -- As the contract writes it.
  schedule   TEXT    NOT NULL,
  -- Why it does not run by itself: the owner or its failures, and that it lost its place. Each is taken back by
  -- something else, so one does not write over the other.
  paused     TEXT    CHECK (paused IN ('owner', 'failures')),
  lost       TEXT    CHECK (lost IN ('botLeftChannel', 'channelRemoved')),
  -- Runs of the schedule that failed, one after the other.
  failures   INTEGER NOT NULL DEFAULT 0,
  -- Its next time. Null while it does not run by itself.
  next       INTEGER,
  -- What the clock said when that was reckoned: no time until then is still to come. A clock that says less was set
  -- back.
  looked     INTEGER NOT NULL,
  -- Each `looked` that a clock set back left ahead of it, as a list, the nearest one last. Once the clock is there
  -- again, no time until then is still to come: either the clock was behind for a moment, or each of those days had
  -- its time since.
  ahead      TEXT    NOT NULL DEFAULT '[]',
  CHECK (next IS NULL OR (paused IS NULL AND lost IS NULL))
) STRICT;
CREATE INDEX routines_by_bot ON routines (bot_id);

-- The ids of those that were removed: a client that names one hears that it is gone, and not that it never was.
CREATE TABLE removed_routines (
  routine_id TEXT PRIMARY KEY
) STRICT, WITHOUT ROWID;

-- The devices that wrote a routine, each until another one dismisses its notice.
CREATE TABLE routine_notices (
  ord         INTEGER PRIMARY KEY AUTOINCREMENT,
  notice_id   TEXT    NOT NULL UNIQUE,
  routine_id  TEXT    NOT NULL REFERENCES routines (routine_id) ON DELETE CASCADE,
  client_id   TEXT    NOT NULL,
  device_name TEXT    NOT NULL,
  what        TEXT    NOT NULL,
  at          TEXT    NOT NULL,
  UNIQUE (routine_id, client_id)
) STRICT;

-- Each time a routine ran, or should have. No two of a routine are for the same moment, so no time begins twice.
CREATE TABLE routine_runs (
  ord        INTEGER PRIMARY KEY AUTOINCREMENT,
  run_id     TEXT    NOT NULL UNIQUE,
  routine_id TEXT    NOT NULL REFERENCES routines (routine_id) ON DELETE CASCADE,
  bot_id     TEXT    NOT NULL REFERENCES bots (bot_id),
  due        INTEGER NOT NULL,
  cause      TEXT    NOT NULL,
  -- Aside is one that did not run, of a time that is ahead since the clock was set back. No client hears of it.
  state      TEXT    NOT NULL CHECK (state IN ('waiting', 'began', 'over', 'aside')),
  -- As the contract writes it.
  progress   TEXT    NOT NULL,
  -- When it came to wait, or was found late. The day of that is the one it may begin on.
  since      INTEGER NOT NULL,
  -- What kept it first, which is why it is late, and what kept it last, which is why it did not run.
  kept_first TEXT,
  kept_last  TEXT,
  started    INTEGER,
  -- How long the bot worked, by the space's age, and since when it is at work now.
  worked     INTEGER NOT NULL DEFAULT 0,
  working    INTEGER,
  -- The last words of the bot in the turns of the run's task, and the newest message there was as the bot came to be
  -- at the one it is at.
  said       TEXT,
  said_from  INTEGER,
  UNIQUE (routine_id, due)
) STRICT;
-- Never beside itself.
CREATE UNIQUE INDEX routine_runs_open ON routine_runs (routine_id) WHERE state IN ('waiting', 'began');
CREATE INDEX routine_runs_waiting ON routine_runs (due) WHERE state = 'waiting';

-- When it began by its schedule, each of which uses up that day. Apart from the runs, or the days that a clock far
-- ahead goes over would push these out of the history, and the real day would have a second run.
CREATE TABLE routine_starts (
  ord        INTEGER PRIMARY KEY AUTOINCREMENT,
  routine_id TEXT    NOT NULL REFERENCES routines (routine_id) ON DELETE CASCADE,
  due        INTEGER NOT NULL,
  started    INTEGER NOT NULL,
  UNIQUE (routine_id, due)
) STRICT;

-- The routine that wrote the message, with its mark, as `[id, mark]`. Null in one of the owner's or of a bot's.
ALTER TABLE messages ADD COLUMN routine TEXT;
-- What the task came from, as the contract writes it. Null for a message.
ALTER TABLE tasks ADD COLUMN origin TEXT;
