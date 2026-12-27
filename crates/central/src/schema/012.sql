-- When the computer was first asked for it, in milliseconds since 1970. What the bot's engine was cut in from then on
-- is begun again in the folder the bot goes to.
ALTER TABLE changes ADD COLUMN at INTEGER NOT NULL DEFAULT 0;
