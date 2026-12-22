-- A store as version 2 of the service wrote it, at commit 5f8e75d, run with its lab bots and
-- driven by a version 2 client: posts, a request that was approved, a message that failed, a
-- request that waits, and a message that was being written when the service stopped. Dumped with
-- SQLite's own dump, with the key of its approval tokens set to zeros. Recorded: never edited.
PRAGMA application_id = 1178755956;
PRAGMA user_version = 2;
BEGIN TRANSACTION;
CREATE TABLE bots (
  ord      INTEGER PRIMARY KEY,
  bot_id   TEXT    NOT NULL UNIQUE,
  name     TEXT    NOT NULL,
  role     TEXT    NOT NULL,
  look     TEXT    NOT NULL,
  pinned   INTEGER NOT NULL,
  activity TEXT    NOT NULL
) STRICT;
INSERT INTO "bots" VALUES(1,'bot_bento','Bento','Keeps the release green','{"shape":"cat","color":"peach","eyes":"sparkle","mouth":"double","cheek":"freckles","temperament":"calm"}',1,'"done"');
INSERT INTO "bots" VALUES(2,'bot_lola','Lola','Reads the alerts','{"shape":"clover","color":"mint","eyes":"moon","mouth":"smile","cheek":"heart","temperament":"lively"}',0,'"writing"');
INSERT INTO "bots" VALUES(3,'bot_nino','Nino','Answers what others ask','{"shape":"bolt","color":"sky","eyes":"star","mouth":"dot","cheek":"plain","temperament":"curious"}',0,'"idle"');
CREATE TABLE channel_bots (
  channel_id TEXT    NOT NULL REFERENCES channels (channel_id),
  ord        INTEGER NOT NULL,
  bot_id     TEXT    NOT NULL REFERENCES bots (bot_id),
  PRIMARY KEY (channel_id, ord),
  UNIQUE (channel_id, bot_id)
) STRICT, WITHOUT ROWID;
INSERT INTO "channel_bots" VALUES('ch_bento',0,'bot_bento');
INSERT INTO "channel_bots" VALUES('ch_lola',0,'bot_lola');
INSERT INTO "channel_bots" VALUES('ch_nino',0,'bot_nino');
INSERT INTO "channel_bots" VALUES('ch_release',0,'bot_bento');
INSERT INTO "channel_bots" VALUES('ch_release',1,'bot_lola');
CREATE TABLE channels (
  ord        INTEGER PRIMARY KEY,
  channel_id TEXT    NOT NULL UNIQUE,
  name       TEXT,
  -- The read marker: a message's `ord`, 0 when nothing was read.
  read_ord   INTEGER NOT NULL DEFAULT 0,
  -- Messages from bots, not being written, after the marker.
  unread     INTEGER NOT NULL DEFAULT 0
) STRICT;
INSERT INTO "channels" VALUES(1,'ch_bento',NULL,2,4);
INSERT INTO "channels" VALUES(2,'ch_lola',NULL,0,1);
INSERT INTO "channels" VALUES(3,'ch_nino',NULL,0,0);
INSERT INTO "channels" VALUES(4,'ch_release','Release',0,0);
CREATE TABLE clients (
  client_id TEXT    PRIMARY KEY,
  -- SHA-256 of the key the client proves itself with.
  key_hash  BLOB    NOT NULL UNIQUE,
  last_seen INTEGER NOT NULL,
  -- How many of its commands are in `commands`.
  remembered INTEGER NOT NULL DEFAULT 0
) STRICT, WITHOUT ROWID;
INSERT INTO "clients" VALUES('client_7f7559912dfa4c54b97d0467c98cebdf',X'5E318F8CF9CBE249A30812B8CA132D691DED7A91991413558DB5758575F5E01F',2636,7);
CREATE TABLE commands (
  client_id  TEXT    NOT NULL REFERENCES clients (client_id) ON DELETE CASCADE,
  command_id TEXT    NOT NULL,
  digest     BLOB    NOT NULL,
  -- `accepted`, `read`, or the reason it was rejected.
  outcome    TEXT    NOT NULL,
  at         INTEGER NOT NULL,
  PRIMARY KEY (client_id, command_id)
) STRICT, WITHOUT ROWID;
INSERT INTO "commands" VALUES('client_7f7559912dfa4c54b97d0467c98cebdf','record-command-000000000001',X'F9F914032BC689211F9DF692234659D0962A4EDA0A14CFFBEFE8BD9373837EF5','accepted',280);
INSERT INTO "commands" VALUES('client_7f7559912dfa4c54b97d0467c98cebdf','record-command-000000000002',X'163026D39DBA046DA5D777222841C56B775B17842743AB7AA7F9A5C9150C01F1','accepted',1185);
INSERT INTO "commands" VALUES('client_7f7559912dfa4c54b97d0467c98cebdf','record-command-000000000004',X'445CDBA381477B50DCF4AE01C93D3D8240E422438E839CB4E0498D5C3A8A6423','accepted',1277);
INSERT INTO "commands" VALUES('client_7f7559912dfa4c54b97d0467c98cebdf','record-command-000000000005',X'17BDFFF2F465C82AE3BFBB1C20333433DC95E9C819AB94AD7F1051E2BDD38D5B','accepted',1462);
INSERT INTO "commands" VALUES('client_7f7559912dfa4c54b97d0467c98cebdf','record-command-000000000006',X'253416D0C4D4AEF762DDE455E9B526CEC952737FE2603C7D55EF75B4A7E06245','accepted',1665);
INSERT INTO "commands" VALUES('client_7f7559912dfa4c54b97d0467c98cebdf','record-command-000000000007',X'FB60A0AE286B060188AAED9C2297DE26847456C5E0707358A0FAC5EC8E6C54BC','accepted',1741);
INSERT INTO "commands" VALUES('client_7f7559912dfa4c54b97d0467c98cebdf','record-command-000000000008',X'AE0E8074BB0DDA44E29EBEADC43A780102B0E8068446B69B3817EDB5EE813267','accepted',2169);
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
INSERT INTO "events" VALUES(1,'2026-12-22T04:43:06.358Z','{"type":"messageCreated","message":{"messageId":"msg_4f356157468f4beba84025f7f45b4278","channelId":"ch_bento","author":{"kind":"person","personId":"p_owner"},"sentAt":"2026-12-22T04:43:06.358Z","text":"hello","attachments":[],"commandId":"record-command-000000000001","state":"complete"}}');
INSERT INTO "events" VALUES(2,'2026-12-22T04:43:06.358Z','{"type":"channelPreviewChanged","channelId":"ch_bento","preview":{"messageId":"msg_4f356157468f4beba84025f7f45b4278","author":{"kind":"person","personId":"p_owner"},"sentAt":"2026-12-22T04:43:06.358Z","text":"hello"}}');
INSERT INTO "events" VALUES(3,'2026-12-22T04:43:06.502Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"thinking"}');
INSERT INTO "events" VALUES(4,'2026-12-22T04:43:06.548Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"writing"}');
INSERT INTO "events" VALUES(5,'2026-12-22T04:43:06.593Z','{"type":"messageCreated","message":{"messageId":"msg_e6ea173437844063a6a33182f5f58b2f","channelId":"ch_bento","author":{"kind":"bot","botId":"bot_bento"},"sentAt":"2026-12-22T04:43:06.593Z","text":"You said: he","attachments":[],"state":"writing"}}');
INSERT INTO "events" VALUES(6,'2026-12-22T04:43:06.731Z','{"type":"messageAppended","messageId":"msg_e6ea173437844063a6a33182f5f58b2f","channelId":"ch_bento","offset":12,"text":"llo. I am a "}');
INSERT INTO "events" VALUES(7,'2026-12-22T04:43:06.87Z','{"type":"messageAppended","messageId":"msg_e6ea173437844063a6a33182f5f58b2f","channelId":"ch_bento","offset":24,"text":"bot of the l"}');
INSERT INTO "events" VALUES(8,'2026-12-22T04:43:07.008Z','{"type":"messageAppended","messageId":"msg_e6ea173437844063a6a33182f5f58b2f","channelId":"ch_bento","offset":36,"text":"ab, and this"}');
INSERT INTO "events" VALUES(9,'2026-12-22T04:43:07.097Z','{"type":"messageAppended","messageId":"msg_e6ea173437844063a6a33182f5f58b2f","channelId":"ch_bento","offset":48,"text":" is all I do"}');
INSERT INTO "events" VALUES(10,'2026-12-22T04:43:07.145Z','{"type":"messageAppended","messageId":"msg_e6ea173437844063a6a33182f5f58b2f","channelId":"ch_bento","offset":60,"text":"."}');
INSERT INTO "events" VALUES(11,'2026-12-22T04:43:07.208Z','{"type":"messageFinished","messageId":"msg_e6ea173437844063a6a33182f5f58b2f","channelId":"ch_bento","length":61}');
INSERT INTO "events" VALUES(12,'2026-12-22T04:43:07.208Z','{"type":"channelPreviewChanged","channelId":"ch_bento","preview":{"messageId":"msg_e6ea173437844063a6a33182f5f58b2f","author":{"kind":"bot","botId":"bot_bento"},"sentAt":"2026-12-22T04:43:06.593Z","text":"You said: hello. I am a bot of the lab, and this is all I do."}}');
INSERT INTO "events" VALUES(13,'2026-12-22T04:43:07.208Z','{"type":"unreadChanged","channelId":"ch_bento","unread":1,"readUpTo":"m_1"}');
INSERT INTO "events" VALUES(14,'2026-12-22T04:43:07.263Z','{"type":"messageCreated","message":{"messageId":"msg_1be62ad89079412091ca0f9c37703b60","channelId":"ch_bento","author":{"kind":"person","personId":"p_owner"},"sentAt":"2026-12-22T04:43:07.263Z","text":"ask first","attachments":[],"commandId":"record-command-000000000002","state":"complete"}}');
INSERT INTO "events" VALUES(15,'2026-12-22T04:43:07.263Z','{"type":"channelPreviewChanged","channelId":"ch_bento","preview":{"messageId":"msg_1be62ad89079412091ca0f9c37703b60","author":{"kind":"person","personId":"p_owner"},"sentAt":"2026-12-22T04:43:07.263Z","text":"ask first"}}');
INSERT INTO "events" VALUES(16,'2026-12-22T04:43:07.276Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"done"}');
INSERT INTO "events" VALUES(17,'2026-12-22T04:43:07.29Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"thinking"}');
INSERT INTO "events" VALUES(18,'2026-12-22T04:43:07.296Z','{"type":"botRequestOpened","request":{"requestId":"req_927c05e23d2e4fdd9b6543095b40e495","botId":"bot_bento","channelId":"ch_bento","openedAt":"2026-12-22T04:43:07.296Z","title":"May I run this command?","summary":"May I push the fix?"}}');
INSERT INTO "events" VALUES(19,'2026-12-22T04:43:07.344Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"awaitingApproval"}');
INSERT INTO "events" VALUES(20,'2026-12-22T04:43:07.355Z','{"type":"botRequestResolved","requestId":"req_927c05e23d2e4fdd9b6543095b40e495","channelId":"ch_bento","resolution":{"by":"client","clientId":"client_7f7559912dfa4c54b97d0467c98cebdf","answer":"approveOnce"}}');
INSERT INTO "events" VALUES(21,'2026-12-22T04:43:07.36Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"writing"}');
INSERT INTO "events" VALUES(22,'2026-12-22T04:43:07.365Z','{"type":"messageCreated","message":{"messageId":"msg_62d8de0bcd084225b54359273ab0f87d","channelId":"ch_bento","author":{"kind":"bot","botId":"bot_bento"},"sentAt":"2026-12-22T04:43:07.365Z","text":"You said yes","attachments":[],"state":"writing"}}');
INSERT INTO "events" VALUES(23,'2026-12-22T04:43:07.411Z','{"type":"messageAppended","messageId":"msg_62d8de0bcd084225b54359273ab0f87d","channelId":"ch_bento","offset":12,"text":", once."}');
INSERT INTO "events" VALUES(24,'2026-12-22T04:43:07.51Z','{"type":"messageFinished","messageId":"msg_62d8de0bcd084225b54359273ab0f87d","channelId":"ch_bento","length":19}');
INSERT INTO "events" VALUES(25,'2026-12-22T04:43:07.51Z','{"type":"channelPreviewChanged","channelId":"ch_bento","preview":{"messageId":"msg_62d8de0bcd084225b54359273ab0f87d","author":{"kind":"bot","botId":"bot_bento"},"sentAt":"2026-12-22T04:43:07.365Z","text":"You said yes, once."}}');
INSERT INTO "events" VALUES(26,'2026-12-22T04:43:07.51Z','{"type":"unreadChanged","channelId":"ch_bento","unread":2,"readUpTo":"m_1"}');
INSERT INTO "events" VALUES(27,'2026-12-22T04:43:07.539Z','{"type":"messageCreated","message":{"messageId":"msg_c73b4eca3df145779d3b253bc35e9225","channelId":"ch_bento","author":{"kind":"person","personId":"p_owner"},"sentAt":"2026-12-22T04:43:07.539Z","text":"fail","attachments":[],"commandId":"record-command-000000000005","state":"complete"}}');
INSERT INTO "events" VALUES(28,'2026-12-22T04:43:07.539Z','{"type":"channelPreviewChanged","channelId":"ch_bento","preview":{"messageId":"msg_c73b4eca3df145779d3b253bc35e9225","author":{"kind":"person","personId":"p_owner"},"sentAt":"2026-12-22T04:43:07.539Z","text":"fail"}}');
INSERT INTO "events" VALUES(29,'2026-12-22T04:43:07.547Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"done"}');
INSERT INTO "events" VALUES(30,'2026-12-22T04:43:07.565Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"thinking"}');
INSERT INTO "events" VALUES(31,'2026-12-22T04:43:07.571Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"writing"}');
INSERT INTO "events" VALUES(32,'2026-12-22T04:43:07.578Z','{"type":"messageCreated","message":{"messageId":"msg_2fcc7f33645d43d18b256ba5c3da1f3e","channelId":"ch_bento","author":{"kind":"bot","botId":"bot_bento"},"sentAt":"2026-12-22T04:43:07.578Z","text":"I started on","attachments":[],"state":"writing"}}');
INSERT INTO "events" VALUES(33,'2026-12-22T04:43:07.671Z','{"type":"messageAppended","messageId":"msg_2fcc7f33645d43d18b256ba5c3da1f3e","channelId":"ch_bento","offset":12,"text":" this and"}');
INSERT INTO "events" VALUES(34,'2026-12-22T04:43:07.73Z','{"type":"messageFailed","messageId":"msg_2fcc7f33645d43d18b256ba5c3da1f3e","channelId":"ch_bento","length":21}');
INSERT INTO "events" VALUES(35,'2026-12-22T04:43:07.73Z','{"type":"channelPreviewChanged","channelId":"ch_bento","preview":{"messageId":"msg_2fcc7f33645d43d18b256ba5c3da1f3e","author":{"kind":"bot","botId":"bot_bento"},"sentAt":"2026-12-22T04:43:07.578Z","text":"I started on this and"}}');
INSERT INTO "events" VALUES(36,'2026-12-22T04:43:07.73Z','{"type":"unreadChanged","channelId":"ch_bento","unread":3,"readUpTo":"m_1"}');
INSERT INTO "events" VALUES(37,'2026-12-22T04:43:07.738Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"error"}');
INSERT INTO "events" VALUES(38,'2026-12-22T04:43:07.743Z','{"type":"messageCreated","message":{"messageId":"msg_5781aa2b3b4f407cab85419354ed2041","channelId":"ch_bento","author":{"kind":"person","personId":"p_owner"},"sentAt":"2026-12-22T04:43:07.743Z","text":"question","attachments":[],"commandId":"record-command-000000000006","state":"complete"}}');
INSERT INTO "events" VALUES(39,'2026-12-22T04:43:07.743Z','{"type":"channelPreviewChanged","channelId":"ch_bento","preview":{"messageId":"msg_5781aa2b3b4f407cab85419354ed2041","author":{"kind":"person","personId":"p_owner"},"sentAt":"2026-12-22T04:43:07.743Z","text":"question"}}');
INSERT INTO "events" VALUES(40,'2026-12-22T04:43:07.759Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"thinking"}');
INSERT INTO "events" VALUES(41,'2026-12-22T04:43:07.763Z','{"type":"botRequestOpened","request":{"requestId":"req_e932fb12e3fd4744af3e292f06022b17","botId":"bot_bento","channelId":"ch_bento","openedAt":"2026-12-22T04:43:07.763Z","title":"Questions for you","summary":"Two things before I open the issues"}}');
INSERT INTO "events" VALUES(42,'2026-12-22T04:43:07.769Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"asking"}');
INSERT INTO "events" VALUES(43,'2026-12-22T04:43:07.819Z','{"type":"messageCreated","message":{"messageId":"msg_dc8e57199764432488db2579296d7df4","channelId":"ch_bento","author":{"kind":"person","personId":"p_owner"},"sentAt":"2026-12-22T04:43:07.819Z","text":"hello again","attachments":[],"commandId":"record-command-000000000007","state":"complete"}}');
INSERT INTO "events" VALUES(44,'2026-12-22T04:43:07.819Z','{"type":"channelPreviewChanged","channelId":"ch_bento","preview":{"messageId":"msg_dc8e57199764432488db2579296d7df4","author":{"kind":"person","personId":"p_owner"},"sentAt":"2026-12-22T04:43:07.819Z","text":"hello again"}}');
INSERT INTO "events" VALUES(45,'2026-12-22T04:43:07.833Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"thinking"}');
INSERT INTO "events" VALUES(46,'2026-12-22T04:43:07.874Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"writing"}');
INSERT INTO "events" VALUES(47,'2026-12-22T04:43:07.88Z','{"type":"messageCreated","message":{"messageId":"msg_5c612516f3d1423b9843b325f2485b6f","channelId":"ch_bento","author":{"kind":"bot","botId":"bot_bento"},"sentAt":"2026-12-22T04:43:07.88Z","text":"You said: he","attachments":[],"state":"writing"}}');
INSERT INTO "events" VALUES(48,'2026-12-22T04:43:07.929Z','{"type":"messageAppended","messageId":"msg_5c612516f3d1423b9843b325f2485b6f","channelId":"ch_bento","offset":12,"text":"llo again. I"}');
INSERT INTO "events" VALUES(49,'2026-12-22T04:43:07.983Z','{"type":"messageAppended","messageId":"msg_5c612516f3d1423b9843b325f2485b6f","channelId":"ch_bento","offset":24,"text":" am a bot of"}');
INSERT INTO "events" VALUES(50,'2026-12-22T04:43:08.036Z','{"type":"messageAppended","messageId":"msg_5c612516f3d1423b9843b325f2485b6f","channelId":"ch_bento","offset":36,"text":" the lab, an"}');
INSERT INTO "events" VALUES(51,'2026-12-22T04:43:08.115Z','{"type":"messageAppended","messageId":"msg_5c612516f3d1423b9843b325f2485b6f","channelId":"ch_bento","offset":48,"text":"d this is al"}');
INSERT INTO "events" VALUES(52,'2026-12-22T04:43:08.179Z','{"type":"messageAppended","messageId":"msg_5c612516f3d1423b9843b325f2485b6f","channelId":"ch_bento","offset":60,"text":"l I do."}');
INSERT INTO "events" VALUES(53,'2026-12-22T04:43:08.235Z','{"type":"messageFinished","messageId":"msg_5c612516f3d1423b9843b325f2485b6f","channelId":"ch_bento","length":67}');
INSERT INTO "events" VALUES(54,'2026-12-22T04:43:08.235Z','{"type":"channelPreviewChanged","channelId":"ch_bento","preview":{"messageId":"msg_5c612516f3d1423b9843b325f2485b6f","author":{"kind":"bot","botId":"bot_bento"},"sentAt":"2026-12-22T04:43:07.88Z","text":"You said: hello again. I am a bot of the lab, and this is all I do."}}');
INSERT INTO "events" VALUES(55,'2026-12-22T04:43:08.235Z','{"type":"unreadChanged","channelId":"ch_bento","unread":4,"readUpTo":"m_1"}');
INSERT INTO "events" VALUES(56,'2026-12-22T04:43:08.241Z','{"type":"botActivityChanged","botId":"bot_bento","activity":"done"}');
INSERT INTO "events" VALUES(57,'2026-12-22T04:43:08.247Z','{"type":"messageCreated","message":{"messageId":"msg_a50b89c32e3842f68ae53b4aecf69500","channelId":"ch_lola","author":{"kind":"person","personId":"p_owner"},"sentAt":"2026-12-22T04:43:08.247Z","text":"silent","attachments":[],"commandId":"record-command-000000000008","state":"complete"}}');
INSERT INTO "events" VALUES(58,'2026-12-22T04:43:08.247Z','{"type":"channelPreviewChanged","channelId":"ch_lola","preview":{"messageId":"msg_a50b89c32e3842f68ae53b4aecf69500","author":{"kind":"person","personId":"p_owner"},"sentAt":"2026-12-22T04:43:08.247Z","text":"silent"}}');
INSERT INTO "events" VALUES(59,'2026-12-22T04:43:08.301Z','{"type":"botActivityChanged","botId":"bot_lola","activity":"thinking"}');
INSERT INTO "events" VALUES(60,'2026-12-22T04:43:08.306Z','{"type":"botActivityChanged","botId":"bot_lola","activity":"writing"}');
INSERT INTO "events" VALUES(61,'2026-12-22T04:43:08.313Z','{"type":"messageCreated","message":{"messageId":"msg_5b4292a13cbb4958b2acaf0f8aa64876","channelId":"ch_lola","author":{"kind":"bot","botId":"bot_lola"},"sentAt":"2026-12-22T04:43:08.313Z","text":"Let me think","attachments":[],"state":"writing"}}');
INSERT INTO "events" VALUES(62,'2026-12-22T04:43:08.36Z','{"type":"messageAppended","messageId":"msg_5b4292a13cbb4958b2acaf0f8aa64876","channelId":"ch_lola","offset":12,"text":" about"}');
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
) STRICT;
INSERT INTO "messages" VALUES(1,'m_0','ch_bento','bot_bento','2026-12-21T07:30:00Z','Good morning',12,'complete',NULL,0);
INSERT INTO "messages" VALUES(2,'m_1','ch_bento',NULL,'2026-12-21T07:40:00Z','Can you fix the HEIC test?',26,'complete',NULL,0);
INSERT INTO "messages" VALUES(3,'m_2','ch_lola','bot_lola','2026-12-21T07:35:00Z','No alert since yesterday.',25,'complete',NULL,0);
INSERT INTO "messages" VALUES(4,'msg_4f356157468f4beba84025f7f45b4278','ch_bento',NULL,'2026-12-22T04:43:06.358Z','hello',5,'complete','record-command-000000000001',NULL);
INSERT INTO "messages" VALUES(5,'msg_e6ea173437844063a6a33182f5f58b2f','ch_bento','bot_bento','2026-12-22T04:43:06.593Z','You said: hello. I am a bot of the lab, and this is all I do.',61,'complete',NULL,11);
INSERT INTO "messages" VALUES(6,'msg_1be62ad89079412091ca0f9c37703b60','ch_bento',NULL,'2026-12-22T04:43:07.263Z','ask first',9,'complete','record-command-000000000002',NULL);
INSERT INTO "messages" VALUES(7,'msg_62d8de0bcd084225b54359273ab0f87d','ch_bento','bot_bento','2026-12-22T04:43:07.365Z','You said yes, once.',19,'complete',NULL,24);
INSERT INTO "messages" VALUES(8,'msg_c73b4eca3df145779d3b253bc35e9225','ch_bento',NULL,'2026-12-22T04:43:07.539Z','fail',4,'complete','record-command-000000000005',NULL);
INSERT INTO "messages" VALUES(9,'msg_2fcc7f33645d43d18b256ba5c3da1f3e','ch_bento','bot_bento','2026-12-22T04:43:07.578Z','I started on this and',21,'failed',NULL,34);
INSERT INTO "messages" VALUES(10,'msg_5781aa2b3b4f407cab85419354ed2041','ch_bento',NULL,'2026-12-22T04:43:07.743Z','question',8,'complete','record-command-000000000006',NULL);
INSERT INTO "messages" VALUES(11,'msg_dc8e57199764432488db2579296d7df4','ch_bento',NULL,'2026-12-22T04:43:07.819Z','hello again',11,'complete','record-command-000000000007',NULL);
INSERT INTO "messages" VALUES(12,'msg_5c612516f3d1423b9843b325f2485b6f','ch_bento','bot_bento','2026-12-22T04:43:07.88Z','You said: hello again. I am a bot of the lab, and this is all I do.',67,'complete',NULL,53);
INSERT INTO "messages" VALUES(13,'msg_a50b89c32e3842f68ae53b4aecf69500','ch_lola',NULL,'2026-12-22T04:43:08.247Z','silent',6,'complete','record-command-000000000008',NULL);
INSERT INTO "messages" VALUES(14,'msg_5b4292a13cbb4958b2acaf0f8aa64876','ch_lola','bot_lola','2026-12-22T04:43:08.313Z','Let me think about',18,'writing',NULL,NULL);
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
INSERT INTO "requests" VALUES(1,'req_927c05e23d2e4fdd9b6543095b40e495','bot_bento','ch_bento:-2','ch_bento',18,X'723AABEFC7AAD4D6F2CD0040CDCDC7F3E5C81259320B6419B23EBAA588A778C2',NULL,'{"by":"client","clientId":"client_7f7559912dfa4c54b97d0467c98cebdf","answer":"approveOnce"}',NULL);
INSERT INTO "requests" VALUES(2,'req_e932fb12e3fd4744af3e292f06022b17','bot_bento','ch_bento:-5','ch_bento',41,X'F771EA7D1BE566AC299202AA1F24B747F68F12A56166BAE12F290F2B6D3BC6D5','{"requestId":"req_e932fb12e3fd4744af3e292f06022b17","botId":"bot_bento","channelId":"ch_bento","openedAt":"2026-12-22T04:43:07.763Z","machine":"torre","title":"Questions for you","summary":"Two things before I open the issues","reason":null,"detail":{"kind":"questions","questions":[{"header":"Labels","prompt":"Which labels do I use?","options":[{"label":"bug","description":"Something is broken"},{"label":"mobile","description":""}],"multiple":true,"ownWords":true,"required":true},{"header":"Note","prompt":"Anything to add?","options":[],"multiple":false,"ownWords":true,"required":false}]},"approvals":["reply"],"refusals":["dismiss"]}',NULL,'{"requestId":"req_e932fb12e3fd4744af3e292f06022b17","botId":"bot_bento","channelId":"ch_bento","openedAt":"2026-12-22T04:43:07.763Z","title":"Questions for you","summary":"Two things before I open the issues"}');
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
, age INTEGER NOT NULL DEFAULT 0) STRICT;
INSERT INTO "space" VALUES(1,'Lume','p_owner','torre',X'0000000000000000000000000000000000000000000000000000000000000000',62,1797914588728,62,NULL,2702);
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
INSERT INTO "writings" VALUES('bot_bento','reply-1',5,0,1,NULL);
INSERT INTO "writings" VALUES('bot_bento','reply-3',7,0,1,NULL);
INSERT INTO "writings" VALUES('bot_bento','reply-4',9,0,1,NULL);
INSERT INTO "writings" VALUES('bot_bento','reply-6',12,0,1,NULL);
INSERT INTO "writings" VALUES('bot_lola','reply-7',14,0,1,2282);
CREATE INDEX messages_by_channel ON messages (channel_id, ord);
CREATE INDEX messages_ended ON messages (ended_seq) WHERE bot_id IS NOT NULL;
CREATE INDEX writings_open ON writings (touched) WHERE touched IS NOT NULL;
CREATE INDEX requests_open ON requests (ord) WHERE resolution IS NULL;
CREATE INDEX requests_opened ON requests (opened_seq);
CREATE INDEX commands_by_age ON commands (at);
CREATE INDEX deliveries_by_bot ON deliveries (bot_id, id);
DELETE FROM "sqlite_sequence";
INSERT INTO "sqlite_sequence" VALUES('messages',14);
INSERT INTO "sqlite_sequence" VALUES('deliveries',7);
INSERT INTO "sqlite_sequence" VALUES('requests',2);
COMMIT;
