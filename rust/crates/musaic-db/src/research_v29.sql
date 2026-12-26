-- v29 (spec 019): research after scans. No table is rebuilt: delegated_work
-- references work_batches, and with foreign keys on a create, copy, drop and
-- rename inside a transaction fails.

-- Who started the scan a record is of.
ALTER TABLE scan_commits ADD COLUMN origin TEXT NOT NULL DEFAULT 'desktop'
    CHECK (origin IN ('desktop','assistant'));

-- What became of the research owed for a scan. A scan that lists no new album
-- has no row; a pruned record takes its row with it.
CREATE TABLE scan_dispatches (
    scan_id                 TEXT PRIMARY KEY REFERENCES scan_commits(id) ON DELETE CASCADE,
    state                   TEXT NOT NULL CHECK (state IN ('owed','done','skipped')),
    consent_id              TEXT,
    batch_id                TEXT,
    -- Requests made, raised in each request's own transaction.
    queued                  INTEGER NOT NULL DEFAULT 0,
    -- Albums left out, by why.
    left_out_already_asked  INTEGER NOT NULL DEFAULT 0,
    left_out_awaiting       INTEGER NOT NULL DEFAULT 0,
    left_out_settled        INTEGER NOT NULL DEFAULT 0,
    left_out_missing        INTEGER NOT NULL DEFAULT 0,
    left_out_held           INTEGER NOT NULL DEFAULT 0,
    left_out_not_askable    INTEGER NOT NULL DEFAULT 0,
    reason                  TEXT CHECK (reason IN
        ('off','paused','assistant_scan','scan_gone','consent_lapsed')),
    waiting_reason          TEXT CHECK (waiting_reason IN
        ('checks_incomplete','looking_up','lookups_incomplete')),
    updated_at              TEXT NOT NULL,
    -- Lookups a catalog service failed, `{album id: [digest, count]}`, so a
    -- restart grants no new tries.
    lookup_failures         TEXT,
    CHECK ((state = 'skipped') = (reason IS NOT NULL)),
    CHECK (state = 'owed' OR waiting_reason IS NULL)
);

-- A batch made after a scan names it. No foreign key: records are pruned,
-- batches stay. Such a batch is stored as `research_all`, which the origin's
-- constraint allows, and read as `after_scan` because it has a scan.
ALTER TABLE work_batches ADD COLUMN scan_id TEXT;

-- The inputs and the stored match a request was made from.
ALTER TABLE delegated_work ADD COLUMN question_digest TEXT;
CREATE INDEX delegated_work_album_kind ON delegated_work(album_id, kind);
