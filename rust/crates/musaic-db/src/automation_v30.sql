-- v30 (spec 020): who confirmed a release, and the runs and decisions of the
-- rule. New tables only: albums is referred to by others and is not rebuilt.

-- One row per album whose release someone confirmed. The mark stays
-- albums.mb_anchor_chosen; every writer of the mark writes or removes this row
-- with it. A mark with no row is the collector's.
CREATE TABLE release_confirmations (
    album_id              TEXT PRIMARY KEY
                              REFERENCES albums(id) ON UPDATE CASCADE ON DELETE CASCADE,
    release_mbid          TEXT NOT NULL,
    release_group_mbid    TEXT,
    confirmed_by          TEXT NOT NULL CHECK (confirmed_by IN ('collector','rule')),
    rule_id               TEXT,
    evidence_digest       TEXT,
    -- No foreign key: the history is pruned, this row stays complete.
    decision_id           TEXT,
    -- The question digest the album had before the rule's write.
    prior_question_digest TEXT,
    confirmed_at          TEXT,
    CHECK ((confirmed_by = 'rule') = (rule_id IS NOT NULL))
);

-- A match chosen before there was a record of it is the collector's.
INSERT INTO release_confirmations
    (album_id, release_mbid, release_group_mbid, confirmed_by, confirmed_at)
SELECT id, mb_release_mbid, mb_release_group_mbid, 'collector', mb_last_checked_at
FROM albums WHERE mb_anchor_chosen = 1 AND mb_release_mbid IS NOT NULL;

CREATE TABLE automation_runs (
    id            TEXT PRIMARY KEY,
    kind          TEXT NOT NULL CHECK (kind IN ('scan','run_now')),
    scan_id       TEXT UNIQUE REFERENCES scan_commits(id) ON DELETE CASCADE,
    scope         TEXT,
    consent_id    TEXT NOT NULL,
    rule_id       TEXT NOT NULL,
    library_path  TEXT NOT NULL,
    library_epoch TEXT NOT NULL,
    state         TEXT NOT NULL CHECK (state IN
        ('owed','evaluating','awaiting_approval','running','done','skipped','cancelled',
         'interrupted')),
    reason        TEXT CHECK (reason IN ('lapsed','scan_gone','no_albums','paused')),
    list_digest   TEXT,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    ended_at      TEXT,
    CHECK ((kind = 'scan') = (scan_id IS NOT NULL)),
    CHECK ((state = 'skipped') = (reason IS NOT NULL))
);

CREATE TABLE automation_decisions (
    id                 TEXT PRIMARY KEY,
    run_id             TEXT NOT NULL REFERENCES automation_runs(id) ON DELETE CASCADE,
    -- Null once the album is removed: a leftover id would block a later rename
    -- onto it.
    album_id           TEXT REFERENCES albums(id) ON UPDATE CASCADE ON DELETE SET NULL,
    title              TEXT NOT NULL DEFAULT '',
    artist             TEXT NOT NULL DEFAULT '',
    -- Null while pending.
    outcome            TEXT CHECK (outcome IN
        ('confirmed','would_confirm','not_unique','incomplete','no_fit','excluded','gone',
         'could_not_evaluate','changed')),
    reason             TEXT,
    release_mbid       TEXT,
    release_group_mbid TEXT,
    evidence           TEXT,
    inputs_digest      TEXT,
    tries              INTEGER NOT NULL DEFAULT 0,
    -- 1 once a library-wide refresh has covered this confirmation.
    refreshed          INTEGER NOT NULL DEFAULT 0,
    decided_at         TEXT,
    UNIQUE (run_id, album_id)
);
CREATE INDEX automation_decisions_album ON automation_decisions(album_id);
