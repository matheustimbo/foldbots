-- Whether the device that let this one in has left the list since. `added_by` alone does not say: it moves up
-- then. Null for a device of an older store, of which nobody can tell, until the one it stands under leaves.
ALTER TABLE devices ADD COLUMN author_removed INTEGER CHECK (author_removed IN (FALSE, TRUE));
