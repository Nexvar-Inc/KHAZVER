ALTER TABLE stages ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;

CREATE TABLE sync_checkpoint (
    peer TEXT PRIMARY KEY,
    snapshot TEXT NOT NULL,
    synchronized_at INTEGER NOT NULL
);
