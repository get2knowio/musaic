-- v31 (spec 021): the runs of the cover rule and the albums of each. New
-- tables only; the release rule's tables are left as they are.

CREATE TABLE cover_runs (
    id            TEXT PRIMARY KEY,
    -- `scan`: owed by a scan. `asked`: the collector asked for it.
    kind          TEXT NOT NULL CHECK (kind IN ('scan','asked')),
    -- Null once the record is trimmed: a list that waits outlives its scan.
    scan_id       TEXT UNIQUE REFERENCES scan_commits(id) ON DELETE SET NULL,
    scope         TEXT,
    consent_id    TEXT NOT NULL,
    library_path  TEXT NOT NULL,
    library_epoch TEXT NOT NULL,
    state         TEXT NOT NULL CHECK (state IN
        ('owed','evaluating','awaiting_approval','running','done','skipped','cancelled',
         'interrupted')),
    reason        TEXT CHECK (reason IN ('lapsed','scan_gone','no_albums','paused')),
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    ended_at      TEXT,
    -- 1 once a library-wide refresh has covered everything the run wrote.
    refreshed     INTEGER NOT NULL DEFAULT 0,
    CHECK (kind = 'scan' OR scan_id IS NULL),
    CHECK ((state = 'skipped') = (reason IS NOT NULL))
);

CREATE TABLE cover_run_albums (
    run_id       TEXT NOT NULL REFERENCES cover_runs(id) ON DELETE CASCADE,
    position     INTEGER NOT NULL,
    -- Null once the album is removed: a leftover id would block a later rename
    -- onto it.
    album_id     TEXT REFERENCES albums(id) ON UPDATE CASCADE ON DELETE SET NULL,
    artist       TEXT NOT NULL DEFAULT '',
    title        TEXT NOT NULL DEFAULT '',
    -- Null while pending.
    outcome      TEXT CHECK (outcome IN
        ('eligible','left_out','written','partly_done','restored','partly_restored','gone')),
    reason       TEXT CHECK (reason IN
        ('not_confirmed','no_release_id','image_unavailable','image_invalid','image_changed',
         'embedded_art','cover_file_present','unreadable','not_writable','same_file',
         'layout_unsupported','held','missing','checks_unfinished',
         'insufficient_recovery_capacity','insufficient_library_capacity','space_unknown',
         'content_changed','release_changed','consent_ended','offline','io','stopped',
         'interrupted','paused','not_approved')),
    release_mbid TEXT,
    image_sha256 TEXT,
    -- Per track, as JSON with bare file names: never a path.
    facts        TEXT,
    tries        INTEGER NOT NULL DEFAULT 0,
    decided_at   TEXT,
    PRIMARY KEY (run_id, position),
    UNIQUE (run_id, album_id)
);
CREATE INDEX cover_run_albums_album ON cover_run_albums(album_id);
