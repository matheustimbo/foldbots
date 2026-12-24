-- A store as the service wrote it with schema 7, at commit 39a1b03, driven by a client of version 5: a bot of
-- the file, one made in a folder that existed (its notice waits), a message to each, one answer, and a bot
-- the computer was asked for and did not answer about. Dumped with SQLite's own dump, with the key of its
-- approval tokens set to zeros and two of its devices. One row is not the service's: the notice of `gone_bot`,
-- since no command of that version removed a bot. Recorded: never edited.
PRAGMA application_id = 1178755956;
PRAGMA user_version = 7;
BEGIN TRANSACTION;
CREATE TABLE space (
  id            INTEGER PRIMARY KEY CHECK (id = 1),
  name          TEXT    NOT NULL,
  owner         TEXT    NOT NULL,
  machine       TEXT    NOT NULL,
  -- The key approval tokens are made with. It never leaves the store.
  secret        BLOB    NOT NULL,
  -- The last `seq` given to an event. It only grows, whatever the event log still holds.
  seq           INTEGER NOT NULL,
  -- When a client was last connected, and the last event then. The away notice counts from it.
  last_here     INTEGER,
  last_here_seq INTEGER NOT NULL DEFAULT 0,
  -- The away notice, as the contract writes it.
  away          TEXT
, age INTEGER NOT NULL DEFAULT 0, space_id TEXT) STRICT;
INSERT INTO space VALUES(1,'Casa','person_66d210cb89324712b7a844e2a695191f','torre',x'0000000000000000000000000000000000000000000000000000000000000000',11,1797839100000,11,NULL,0,'sp_62599fcc68dc4ab2b9a50308730afcfc');
CREATE TABLE bots (
  ord      INTEGER PRIMARY KEY,
  bot_id   TEXT    NOT NULL UNIQUE,
  name     TEXT    NOT NULL,
  role     TEXT    NOT NULL,
  look     TEXT    NOT NULL,
  pinned   INTEGER NOT NULL,
  activity TEXT    NOT NULL
, job TEXT) STRICT;
INSERT INTO bots VALUES(1,'lia','Lia','Lab','{"shape":"cat","color":"peach","eyes":"sparkle","mouth":"double","cheek":"freckles","temperament":"calm"}',0,'"idle"',NULL);
INSERT INTO bots VALUES(2,'zzqvisii5dd6jitiixmq7w4wt5','Pipa','Convites','{"shape":"cat","color":"peach","eyes":"sparkle","mouth":"double","cheek":"freckles","temperament":"calm"}',0,'"idle"','Convites');
CREATE TABLE channels (
  ord        INTEGER PRIMARY KEY,
  channel_id TEXT    NOT NULL UNIQUE,
  name       TEXT,
  -- The read marker: a message's `ord`, 0 when nothing was read.
  read_ord   INTEGER NOT NULL DEFAULT 0,
  -- Messages from bots, not being written, after the marker.
  unread     INTEGER NOT NULL DEFAULT 0
) STRICT;
INSERT INTO channels VALUES(1,'ch_2143f15099764463b1b7806eb033f464',NULL,0,0);
INSERT INTO channels VALUES(2,'ch_ec70fa4a83944fe5bf583435a7f4e94d',NULL,0,1);
CREATE TABLE channel_bots (
  channel_id TEXT    NOT NULL REFERENCES channels (channel_id),
  ord        INTEGER NOT NULL,
  bot_id     TEXT    NOT NULL REFERENCES bots (bot_id),
  PRIMARY KEY (channel_id, ord),
  UNIQUE (channel_id, bot_id)
) STRICT, WITHOUT ROWID;
INSERT INTO channel_bots VALUES('ch_2143f15099764463b1b7806eb033f464',0,'lia');
INSERT INTO channel_bots VALUES('ch_ec70fa4a83944fe5bf583435a7f4e94d',0,'zzqvisii5dd6jitiixmq7w4wt5');
CREATE TABLE messages (
  ord        INTEGER PRIMARY KEY AUTOINCREMENT,
  message_id TEXT    NOT NULL UNIQUE,
  channel_id TEXT    NOT NULL REFERENCES channels (channel_id),
  -- The bot that wrote it, or null for the owner.
  bot_id     TEXT    REFERENCES bots (bot_id),
  sent_at    TEXT    NOT NULL,
  text       TEXT    NOT NULL,
  -- In code points.
  length     INTEGER NOT NULL,
  state      TEXT    NOT NULL CHECK (state IN ('writing', 'complete', 'failed')),
  command_id TEXT,
  -- The event that ended it. Null while it is being written.
  ended_seq  INTEGER
, failure TEXT) STRICT;
INSERT INTO messages VALUES(1,'msg_a1be38d376b341feac0c6dca96ee9423','ch_2143f15099764463b1b7806eb033f464',NULL,'2026-12-21T07:45:00Z','oi, Lia',7,'complete','test-command-0000000000000003',NULL,NULL);
INSERT INTO messages VALUES(2,'msg_d4c40871901d4c7d94e970d6b575e9be','ch_ec70fa4a83944fe5bf583435a7f4e94d',NULL,'2026-12-21T07:45:00Z','oi, Pipa',8,'complete','test-command-0000000000000004',NULL,NULL);
INSERT INTO messages VALUES(3,'msg_f496e68a8ca14c8bb395e08c022976ad','ch_ec70fa4a83944fe5bf583435a7f4e94d','zzqvisii5dd6jitiixmq7w4wt5','2026-12-21T07:45:00Z','Oi!',3,'complete',NULL,9,NULL);
CREATE TABLE writings (
  bot_id      TEXT    NOT NULL REFERENCES bots (bot_id),
  key         TEXT    NOT NULL,
  -- The message being written, or the last one.
  message_ord INTEGER NOT NULL REFERENCES messages (ord),
  -- Code points in the messages before it, and how many messages there are.
  before      INTEGER NOT NULL,
  parts       INTEGER NOT NULL,
  -- When its last piece arrived. Null once it ended.
  touched     INTEGER,
  PRIMARY KEY (bot_id, key)
) STRICT, WITHOUT ROWID;
INSERT INTO writings VALUES('zzqvisii5dd6jitiixmq7w4wt5','m',3,0,1,NULL);
CREATE TABLE requests (
  ord         INTEGER PRIMARY KEY AUTOINCREMENT,
  request_id  TEXT    NOT NULL UNIQUE,
  bot_id      TEXT    NOT NULL REFERENCES bots (bot_id),
  key         TEXT    NOT NULL,
  channel_id  TEXT    NOT NULL REFERENCES channels (channel_id),
  opened_seq  INTEGER NOT NULL,
  -- SHA-256 of what was asked, to tell a repeated report from another request under its key.
  digest      BLOB    NOT NULL,
  -- The whole request as the contract writes it. Null once it ended: nothing reads it again.
  request     TEXT,
  -- How it ended, as the contract writes it. Null while it waits.
  resolution  TEXT, summary TEXT,
  UNIQUE (bot_id, key),
  CHECK ((request IS NULL) = (resolution IS NOT NULL))
) STRICT;
CREATE TABLE clients (
  client_id TEXT    PRIMARY KEY,
  -- SHA-256 of the key the client proves itself with.
  key_hash  BLOB    NOT NULL UNIQUE,
  remembered INTEGER NOT NULL DEFAULT 0
) STRICT, WITHOUT ROWID;
INSERT INTO clients VALUES('client_phone',x'b6d86bae390eb35d0062c4c56459efedcda44c09a97a24f8f71c608f9e06e827',0);
INSERT INTO clients VALUES('client_web',x'bfdd36e2a0a75728f8658c9b7953d5f2c60925b613440a2130b83953866a27e0',4);
CREATE TABLE commands (
  client_id  TEXT    NOT NULL REFERENCES clients (client_id) ON DELETE CASCADE,
  command_id TEXT    NOT NULL,
  digest     BLOB    NOT NULL,
  -- `accepted`, `read`, or the reason it was rejected.
  outcome    TEXT    NOT NULL,
  at         INTEGER NOT NULL,
  PRIMARY KEY (client_id, command_id)
) STRICT, WITHOUT ROWID;
INSERT INTO commands VALUES('client_web','test-command-0000000000000002',x'b2710570e3c090fabe731606c817d559a9003a9d9cd75369b800bc82442b0d98','accepted',0);
INSERT INTO commands VALUES('client_web','test-command-0000000000000003',x'6dbd251bb51e7b64a4aa99a3a5ac3c506ed95aaf8a10006739bb9492fc1506c1','accepted',0);
INSERT INTO commands VALUES('client_web','test-command-0000000000000004',x'17b89659e111e2d3de2f94cd591dd1fc0fe747970d51fefc5177a9c7e2b778e7','accepted',0);
INSERT INTO commands VALUES('client_web','test-command-0000000000000005',x'77bb325277b2191af4e1f04d6c15230bed92b8b9f835c1f712325b4a82e223c3','making',0);
CREATE TABLE deliveries (
  id     INTEGER PRIMARY KEY AUTOINCREMENT,
  bot_id TEXT    NOT NULL REFERENCES bots (bot_id),
  body   TEXT    NOT NULL
) STRICT;
CREATE TABLE events (
  seq   INTEGER PRIMARY KEY,
  at    TEXT NOT NULL,
  event TEXT NOT NULL
) STRICT;
INSERT INTO events VALUES(1,'2026-12-21T07:45:00Z','{"type":"computerChanged","computer":"reachable"}');
INSERT INTO events VALUES(2,'2026-12-21T07:45:00Z','{"type":"botChanged","bot":{"botId":"zzqvisii5dd6jitiixmq7w4wt5","name":"Pipa","role":"Convites","job":"Convites","look":{"shape":"cat","color":"peach","eyes":"sparkle","mouth":"double","cheek":"freckles","temperament":"calm"},"pinned":false,"activity":"idle","spaceId":"sp_62599fcc68dc4ab2b9a50308730afcfc","paused":false,"madeInFile":false,"folderNotice":{"noticeId":"ntc_0b810ed3e2e5480d81cf2dfbdfb151a6","clientId":"client_web","deviceName":"web","folderName":"cartazes","at":"2026-12-21T07:45:00Z","waiting":0}}}');
INSERT INTO events VALUES(3,'2026-12-21T07:45:00Z','{"type":"channelChanged","channel":{"channelId":"ch_ec70fa4a83944fe5bf583435a7f4e94d","name":null,"botIds":["zzqvisii5dd6jitiixmq7w4wt5"],"unread":0,"readUpTo":null,"lastMessage":null,"spaceId":"sp_62599fcc68dc4ab2b9a50308730afcfc"}}');
INSERT INTO events VALUES(4,'2026-12-21T07:45:00Z','{"type":"messageCreated","message":{"messageId":"msg_a1be38d376b341feac0c6dca96ee9423","channelId":"ch_2143f15099764463b1b7806eb033f464","author":{"kind":"person","personId":"person_66d210cb89324712b7a844e2a695191f"},"sentAt":"2026-12-21T07:45:00Z","text":"oi, Lia","attachments":[],"commandId":"test-command-0000000000000003","state":"complete"}}');
INSERT INTO events VALUES(5,'2026-12-21T07:45:00Z','{"type":"channelPreviewChanged","channelId":"ch_2143f15099764463b1b7806eb033f464","preview":{"messageId":"msg_a1be38d376b341feac0c6dca96ee9423","author":{"kind":"person","personId":"person_66d210cb89324712b7a844e2a695191f"},"sentAt":"2026-12-21T07:45:00Z","text":"oi, Lia"}}');
INSERT INTO events VALUES(6,'2026-12-21T07:45:00Z','{"type":"messageCreated","message":{"messageId":"msg_d4c40871901d4c7d94e970d6b575e9be","channelId":"ch_ec70fa4a83944fe5bf583435a7f4e94d","author":{"kind":"person","personId":"person_66d210cb89324712b7a844e2a695191f"},"sentAt":"2026-12-21T07:45:00Z","text":"oi, Pipa","attachments":[],"commandId":"test-command-0000000000000004","state":"complete"}}');
INSERT INTO events VALUES(7,'2026-12-21T07:45:00Z','{"type":"channelPreviewChanged","channelId":"ch_ec70fa4a83944fe5bf583435a7f4e94d","preview":{"messageId":"msg_d4c40871901d4c7d94e970d6b575e9be","author":{"kind":"person","personId":"person_66d210cb89324712b7a844e2a695191f"},"sentAt":"2026-12-21T07:45:00Z","text":"oi, Pipa"}}');
INSERT INTO events VALUES(8,'2026-12-21T07:45:00Z','{"type":"messageCreated","message":{"messageId":"msg_f496e68a8ca14c8bb395e08c022976ad","channelId":"ch_ec70fa4a83944fe5bf583435a7f4e94d","author":{"kind":"bot","botId":"zzqvisii5dd6jitiixmq7w4wt5"},"sentAt":"2026-12-21T07:45:00Z","text":"Oi!","attachments":[],"state":"writing"}}');
INSERT INTO events VALUES(9,'2026-12-21T07:45:00Z','{"type":"messageFinished","messageId":"msg_f496e68a8ca14c8bb395e08c022976ad","channelId":"ch_ec70fa4a83944fe5bf583435a7f4e94d","length":3}');
INSERT INTO events VALUES(10,'2026-12-21T07:45:00Z','{"type":"channelPreviewChanged","channelId":"ch_ec70fa4a83944fe5bf583435a7f4e94d","preview":{"messageId":"msg_f496e68a8ca14c8bb395e08c022976ad","author":{"kind":"bot","botId":"zzqvisii5dd6jitiixmq7w4wt5"},"sentAt":"2026-12-21T07:45:00Z","text":"Oi!"}}');
INSERT INTO events VALUES(11,'2026-12-21T07:45:00Z','{"type":"unreadChanged","channelId":"ch_ec70fa4a83944fe5bf583435a7f4e94d","unread":1,"readUpTo":null}');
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
  gone_age  INTEGER, author_removed INTEGER CHECK (author_removed IN (FALSE, TRUE)),
  CHECK ((gone IS NULL) = (gone_age IS NULL)),
  CHECK (gone IS NULL OR added_by IS NULL)
) STRICT;
INSERT INTO devices VALUES(1,'client_web','web',x'bf98ebed3004b54e077d0da146ea00c66a3817952bae55eedc69b8800ebbaff4','2026-12-21T07:45:00Z','2026-12-21T07:45:00Z',0,'thisComputer',1,NULL,NULL,NULL,NULL);
INSERT INTO devices VALUES(2,'client_phone','phone',x'fb312ff574d74e387c84e415ee8e785d11ef40172434664cc45e7d636b22477c','2026-12-21T07:45:00Z','2026-12-21T07:45:00Z',0,'thisComputer',1,NULL,NULL,NULL,NULL);
CREATE TABLE app_bots (
  bot_id TEXT PRIMARY KEY REFERENCES bots(bot_id) ON DELETE CASCADE,
  space_id TEXT NOT NULL,
  -- Which places of the bot are meant, for the computer: a new folder is a new generation.
  generation INTEGER NOT NULL,
  -- From the owner's home on, to show. Never the real path.
  folder TEXT NOT NULL,
  -- The contract's words.
  acts TEXT NOT NULL,
  publishes TEXT NOT NULL,
  strength TEXT NOT NULL
) STRICT;
INSERT INTO app_bots VALUES('zzqvisii5dd6jitiixmq7w4wt5','sp_62599fcc68dc4ab2b9a50308730afcfc',1,'Projetos/cartazes','directly','asksToSend','fastest');
CREATE TABLE wishes (
  ord INTEGER PRIMARY KEY AUTOINCREMENT,
  bot_id TEXT NOT NULL UNIQUE,
  generation INTEGER NOT NULL,
  client_id TEXT NOT NULL,
  device_name TEXT NOT NULL,
  command_id TEXT NOT NULL,
  -- The contract's `makeBot`, as it came.
  command TEXT NOT NULL,
  -- The owner was told that nothing changed, and the computer is yet to take back what it did.
  off INTEGER NOT NULL DEFAULT FALSE CHECK (off IN (FALSE, TRUE))
) STRICT;
INSERT INTO wishes VALUES(2,'rksnecn6otromx63whz6yy25oy',1,'client_web','web','test-command-0000000000000005','{"spaceId":"sp_62599fcc68dc4ab2b9a50308730afcfc","name":"Bento","job":"Convites","look":{"shape":"cat","color":"peach","eyes":"sparkle","mouth":"double","cheek":"freckles","temperament":"calm"},"folder":{"kind":"fresh","name":"festa"},"acts":"directly","publishes":"asksToSend","strength":"fastest"}',0);
CREATE TABLE answers (
  client_id TEXT NOT NULL,
  command_id TEXT NOT NULL,
  reply TEXT NOT NULL,
  PRIMARY KEY (client_id, command_id),
  FOREIGN KEY (client_id, command_id) REFERENCES commands(client_id, command_id) ON DELETE CASCADE
) STRICT;
INSERT INTO answers VALUES('client_web','test-command-0000000000000002','{"type":"botMade","botId":"zzqvisii5dd6jitiixmq7w4wt5","channelId":"ch_ec70fa4a83944fe5bf583435a7f4e94d","folder":"Projetos/cartazes"}');
CREATE TABLE notices (
  ord INTEGER PRIMARY KEY AUTOINCREMENT,
  notice_id TEXT NOT NULL UNIQUE,
  bot_id TEXT NOT NULL,
  client_id TEXT NOT NULL,
  device_name TEXT NOT NULL,
  folder_name TEXT NOT NULL,
  at TEXT NOT NULL
) STRICT;
INSERT INTO notices VALUES(1,'ntc_0b810ed3e2e5480d81cf2dfbdfb151a6','zzqvisii5dd6jitiixmq7w4wt5','client_web','web','cartazes','2026-12-21T07:45:00Z');
INSERT INTO notices VALUES(2,'ntc_of_a_bot_that_is_gone','gone_bot','client_phone','phone','relatorios','2026-12-21T07:45:00Z');
PRAGMA writable_schema=ON;
CREATE TABLE IF NOT EXISTS sqlite_sequence(name,seq);
DELETE FROM sqlite_sequence;
INSERT INTO sqlite_sequence VALUES('devices',31);
INSERT INTO sqlite_sequence VALUES('wishes',2);
INSERT INTO sqlite_sequence VALUES('notices',2);
INSERT INTO sqlite_sequence VALUES('messages',3);
INSERT INTO sqlite_sequence VALUES('deliveries',2);
CREATE INDEX messages_by_channel ON messages (channel_id, ord);
CREATE INDEX messages_ended ON messages (ended_seq) WHERE bot_id IS NOT NULL;
CREATE INDEX writings_open ON writings (touched) WHERE touched IS NOT NULL;
CREATE INDEX requests_open ON requests (ord) WHERE resolution IS NULL;
CREATE INDEX requests_opened ON requests (opened_seq);
CREATE INDEX commands_by_age ON commands (at);
CREATE INDEX deliveries_by_bot ON deliveries (bot_id, id);
CREATE INDEX requests_ended ON requests (channel_id, ord)
  WHERE resolution IS NOT NULL AND summary IS NOT NULL;
CREATE INDEX devices_by_author ON devices (added_by) WHERE added_by IS NOT NULL;
CREATE INDEX notices_of_a_bot ON notices (bot_id, ord);
PRAGMA writable_schema=OFF;
COMMIT;
