-- The devices the owner authorised. A device is a client: `clients` holds the hash of its key and the
-- memory of its commands. A client with no row here never proved who it is.
CREATE TABLE devices (
  -- The order they were added in. It is never given twice, so it names one authorisation: a device
  -- that left and was let in again has another.
  ord       INTEGER PRIMARY KEY AUTOINCREMENT,
  client_id TEXT    NOT NULL UNIQUE REFERENCES clients (client_id),
  name      TEXT    NOT NULL,
  -- SHA-256 of its token. The token is with the device alone.
  token     BLOB    NOT NULL UNIQUE,
  added_at  TEXT    NOT NULL,
  -- When it was last seen, by the wall clock for the owner and by the space's age for the service.
  seen_at   TEXT    NOT NULL,
  seen      INTEGER NOT NULL,
  way       TEXT    NOT NULL,
  noticed   INTEGER NOT NULL,
  -- The device that let it in. Null for the computer's own command.
  added_by  TEXT    REFERENCES devices (client_id),
  -- Null while it is authorised. The row then stays for a while, only to tell the device why.
  gone      TEXT    CHECK (gone IN ('removed', 'expired')),
  -- The space's age then.
  gone_age  INTEGER,
  CHECK ((gone IS NULL) = (gone_age IS NULL)),
  CHECK (gone IS NULL OR added_by IS NULL)
) STRICT;
CREATE INDEX devices_by_author ON devices (added_by) WHERE added_by IS NOT NULL;
