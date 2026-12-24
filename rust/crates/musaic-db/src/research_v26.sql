-- v25 -> v26 (spec 015): what the app's own lookups came to, which action
-- queued a batch, and what a request was made against.
CREATE TABLE local_attempts (
    album_id TEXT NOT NULL REFERENCES albums(id) ON UPDATE CASCADE ON DELETE CASCADE,
    inputs_digest TEXT NOT NULL,
    outcome TEXT NOT NULL CHECK (outcome IN ('matched','no_match','ambiguous','failed')),
    reason TEXT CHECK (reason IN ('offline','service','audio_incomplete')),
    cover TEXT CHECK (cover IN ('found','none')),
    unmatched_tracks INTEGER CHECK (unmatched_tracks >= 0),
    at INTEGER NOT NULL,
    CHECK ((outcome = 'failed') = (reason IS NOT NULL)),
    PRIMARY KEY (album_id, inputs_digest)
);

-- `check_id` stays NOT NULL (changing it would rebuild a table delegated_work
-- refers to); a research_all batch writes it empty.
ALTER TABLE work_batches ADD COLUMN origin TEXT NOT NULL DEFAULT 'fix_all'
    CHECK (origin IN ('fix_all','research_all'));

ALTER TABLE delegated_work ADD COLUMN attempt_digest TEXT;
