-- v28 (spec 018): what each committed scan found. Written only by the
-- snapshot save, in its transaction.
CREATE TABLE scan_commits (
    -- Commit order. Never reused: the newest record is never deleted.
    seq               INTEGER PRIMARY KEY,
    id                TEXT NOT NULL UNIQUE,
    library_path      TEXT NOT NULL,
    library_epoch     TEXT NOT NULL,
    committed_at      TEXT NOT NULL,
    first_scan        INTEGER NOT NULL CHECK (first_scan IN (0, 1)),
    album_count       INTEGER NOT NULL,
    new_count         INTEGER NOT NULL,
    changed_count     INTEGER NOT NULL,
    returned_count    INTEGER NOT NULL,
    missing_count     INTEGER NOT NULL,
    last_check_run_id INTEGER NOT NULL
);
CREATE INDEX scan_commits_library ON scan_commits(library_path, seq);
-- A rename or adoption moves a row with its album (the cascade); a merge
-- moves it to the survivor before the member rows are deleted.
CREATE TABLE scan_commit_albums (
    scan_id  TEXT NOT NULL REFERENCES scan_commits(id) ON DELETE CASCADE,
    album_id TEXT NOT NULL REFERENCES albums(id) ON DELETE CASCADE ON UPDATE CASCADE,
    kind     TEXT NOT NULL CHECK (kind IN ('new', 'changed', 'returned', 'missing')),
    PRIMARY KEY (scan_id, album_id)
);
CREATE INDEX scan_commit_albums_album ON scan_commit_albums(album_id);
-- The albums a completed check run could not evaluate (a JSON list of ids).
ALTER TABLE check_runs ADD COLUMN unevaluated_json TEXT;
