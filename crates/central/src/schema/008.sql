-- What the service keeps of the updates it asks for. The updater keeps the rest in a file of its own, which
-- does not go back when an older copy of this store comes back. So each is read against the other.

CREATE TABLE updates (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  -- The number of the last order given. One given later is greater.
  number INTEGER NOT NULL DEFAULT 0,
  -- The version that ran when the updater was last heard, by its number and its commit.
  running TEXT,
  -- The last end the updater told that was taken down here.
  taken_down TEXT,
  -- The last one the updater told as left that was taken down here.
  left_down TEXT,
  -- The contract's `last` and `left`.
  last TEXT,
  gone TEXT
) STRICT;
INSERT INTO updates (id) VALUES (1);

-- The update that is under way. It is written before the updater is asked for it, and it outlives the device
-- that asked, so it names it and does not refer to it.
CREATE TABLE update_run (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  run_id TEXT NOT NULL,
  -- Null when it was begun at the computer.
  client_id TEXT,
  device_name TEXT,
  at TEXT NOT NULL,
  -- The same by the wall clock, in milliseconds, and by the space's age.
  wall INTEGER NOT NULL,
  age INTEGER NOT NULL,
  -- What it brings: the updater's name for it, and the offer as the clients were told of it.
  offer_commit TEXT NOT NULL,
  offer TEXT NOT NULL,
  -- The contract's word, and when that phase began.
  phase TEXT NOT NULL,
  since TEXT NOT NULL,
  -- The number of the order that asked for it. Null when it was begun at the computer.
  asked INTEGER,
  -- When it began, by the updater. Null until it says so.
  began TEXT,
  -- The updater took that order.
  taken INTEGER NOT NULL DEFAULT 0,
  -- The order to leave it, and the device that asked for that. Null when none did: the updater did not take the
  -- order to begin, and this one stands in its place so that it never does.
  leave INTEGER,
  leave_client_id TEXT,
  leave_device_name TEXT
) STRICT;

-- The notices that a device began an update, until another dismisses each. They outlive the device.
CREATE TABLE update_notices (
  ord INTEGER PRIMARY KEY AUTOINCREMENT,
  notice_id TEXT NOT NULL UNIQUE,
  client_id TEXT NOT NULL,
  device_name TEXT NOT NULL,
  offer_commit TEXT NOT NULL,
  at TEXT NOT NULL,
  -- The space's age then.
  age INTEGER NOT NULL
) STRICT;

-- How many updates to each offer failed or went back.
CREATE TABLE update_failures (
  offer_commit TEXT PRIMARY KEY,
  count INTEGER NOT NULL
) STRICT;

-- The updates begun of late, by the space's age, for the bound on how many a device may begin.
CREATE TABLE update_starts (
  client_id TEXT NOT NULL,
  age INTEGER NOT NULL
) STRICT;
