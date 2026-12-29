-- v32: a scan's research can wait for checks that have still to run
-- (`checks_running`), apart from ones that could not finish. SQLite cannot
-- change a constraint, so the table is made again and its rows are copied.
-- Nothing refers to it and it has no index, so nothing else is touched; the
-- old one is renamed first, so the new one is created under its own name.
ALTER TABLE scan_dispatches RENAME TO previous_scan_dispatches;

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
        ('checks_running','checks_incomplete','looking_up','lookups_incomplete')),
    updated_at              TEXT NOT NULL,
    -- Lookups a catalog service failed, `{album id: [digest, count]}`, so a
    -- restart grants no new tries.
    lookup_failures         TEXT,
    CHECK ((state = 'skipped') = (reason IS NOT NULL)),
    CHECK (state = 'owed' OR waiting_reason IS NULL)
);

INSERT INTO scan_dispatches
    (scan_id, state, consent_id, batch_id, queued, left_out_already_asked, left_out_awaiting,
     left_out_settled, left_out_missing, left_out_held, left_out_not_askable, reason,
     waiting_reason, updated_at, lookup_failures)
SELECT scan_id, state, consent_id, batch_id, queued, left_out_already_asked, left_out_awaiting,
     left_out_settled, left_out_missing, left_out_held, left_out_not_askable, reason,
     waiting_reason, updated_at, lookup_failures
FROM previous_scan_dispatches ORDER BY rowid;

DROP TABLE previous_scan_dispatches;
