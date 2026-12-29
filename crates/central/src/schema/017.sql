-- Pending uploads are visible only to the device that made them. Posting moves
-- the bytes into file_bytes in the transaction that writes the message.
CREATE TABLE uploads (
  id TEXT PRIMARY KEY,
  device INTEGER NOT NULL,
  since INTEGER NOT NULL,
  reference TEXT NOT NULL,
  picture TEXT NOT NULL,
  bytes BLOB NOT NULL
) STRICT;
