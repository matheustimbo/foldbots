-- The door asks every client for a credential from here on, so a client is a device. One that never was a
-- device proved nothing, and could not come back as itself: it goes, with the memory of its commands.
DELETE FROM clients WHERE client_id NOT IN (SELECT client_id FROM devices);

-- It said which of the clients to forget first. There are no more of them than the owner let in.
ALTER TABLE clients DROP COLUMN last_seen;
