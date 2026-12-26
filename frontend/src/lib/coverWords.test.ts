import { describe, expect, it } from "vitest";

import {
  ELIGIBILITY_WORDS,
  EFFECT_WORDS,
  EVIDENCE_WORDS,
  FILE_STATE_WORDS,
  LIMIT_WORDS,
  NEVER_WORDS,
  OUTCOME_WORDS,
  REASON_WORDS,
  RECOVERY_WORDS,
  RESTORE_WORDS,
  STOP_WORDS,
  TIMING_WORDS,
  bytesText,
  coverCountsSentence,
  coverRunStateText,
  reasonText,
  restoredText,
  scanCoversSentence,
} from "@/lib/coverWords";
import { coverCounts, coverRun, scanCovers } from "@/test/covers";

// The codes of the server's closed lists (musaic-services cover_rule.rs and
// musaic-db cover_runs.rs).
const TERMS: [Record<string, string>, string][] = [
  [
    ELIGIBILITY_WORDS,
    "present chosen_release checks_finished tracks_rebuildable tracks_writable no_art no_cover_file not_held recovery_capacity library_capacity",
  ],
  [EVIDENCE_WORDS, "front_image_of_exact_release converted_to_jpeg verified_by_digest"],
  [EFFECT_WORDS, "embeds_front_picture_in_every_track writes_cover_jpg_in_album_folder"],
  [
    RECOVERY_WORDS,
    "stored_before_first_write kept_in_config_folder bounded_by_free_space size_shown_and_discarded_only_when_confirmed restores_only_unchanged_files restores_bytes_not_times_or_links",
  ],
  [TIMING_WORDS, "after_scan prepare_now writes_only_after_approval"],
  [
    NEVER_WORDS,
    "writes_before_approval replaces_or_removes_art changes_other_tags renames_or_moves merges_or_removes_albums confirms_release contacts_assistant approves_anything",
  ],
  [
    LIMIT_WORDS,
    "not_every_change_can_be_restored a_file_edited_since_is_left_as_it_is folder_write_is_checked_at_the_approved_turn an_edit_during_a_write_is_found_afterwards",
  ],
  [STOP_WORDS, "pause turn_off stop_run mode_manual library_change database_restore rule_change"],
  [
    REASON_WORDS,
    "not_confirmed no_release_id missing held checks_unfinished unreadable layout_unsupported same_file embedded_art cover_file_present not_writable image_unavailable image_invalid image_changed offline insufficient_recovery_capacity insufficient_library_capacity space_unknown content_changed release_changed consent_ended paused stopped interrupted not_approved io",
  ],
  [OUTCOME_WORDS, "eligible left_out written partly_done restored partly_restored gone writing restoring kept"],
  [
    FILE_STATE_WORDS,
    "pending recovery_kept staged written different restoring restored left_edited left_missing left_copies left_renamed",
  ],
  [RESTORE_WORDS, "restored left_edited left_missing left_copies left_renamed recovery_damaged untouched"],
];

describe("the cover rule's words", () => {
  it.each(TERMS.map(([words, codes], i) => [i, words, codes] as const))(
    "every term of list %i has words",
    (_i, words, codes) => {
      for (const code of codes.split(" ")) {
        expect(words[code], code).toBeTruthy();
      }
      expect(Object.keys(words).sort()).toEqual(codes.split(" ").sort());
    },
  );

  it("has words for every state of a run, and an unknown reason is itself", () => {
    for (const state of [
      "owed",
      "evaluating",
      "awaiting_approval",
      "running",
      "done",
      "skipped",
      "cancelled",
      "interrupted",
    ] as const) {
      expect(coverRunStateText(coverRun({ state }), false)).not.toContain("_");
    }
    expect(coverRunStateText(coverRun({ state: "running" }), true)).toBe("Paused");
    expect(reasonText("something_new")).toBe("something_new");
  });

  it("never says that every change can be undone", () => {
    const all = TERMS.flatMap(([words]) => Object.values(words)).join(" ");
    expect(all).not.toMatch(/(?<!not )(every|all) changes? can (always )?be (undone|restored)/i);
    expect(all).not.toMatch(/fully reversible/i);
    expect(LIMIT_WORDS.not_every_change_can_be_restored).toMatch(/not every/i);
  });

  it("says counts, sizes and what a restore left", () => {
    expect(coverCountsSentence(coverRun({ state: "done", counts: coverCounts({ written: 1, leftOut: 2 }) }))).toBe(
      "1 written, 2 left out.",
    );
    expect(
      coverCountsSentence(coverRun({ state: "running", counts: coverCounts({ written: 1, eligible: 2, pending: 1 }) })),
    ).toBe("1 written, 1 being written, 2 still to write.");
    expect(coverCountsSentence(coverRun({ state: "evaluating", counts: coverCounts({ pending: 3, leftOut: 1 }) }))).toBe(
      "1 left out, 3 still to look at.",
    );
    expect(coverCountsSentence(coverRun({ state: "done", counts: coverCounts() }))).toBe("No albums.");
    expect(bytesText(512)).toBe("512 B");
    expect(bytesText(2048)).toBe("2.0 KB");
    expect(bytesText(3 * 1024 * 1024)).toBe("3.0 MB");
    expect(bytesText(5 * 1024 ** 3)).toBe("5.0 GB");
    expect(
      restoredText({
        files: [
          { name: "01.flac", result: "restored" },
          { name: "02.flac", result: "left_edited" },
        ],
        sidecar: "restored",
        damaged: false,
      }),
    ).toBe("2 files restored. Left as they are: 02.flac (edited since).");
    expect(
      restoredText({ files: [{ name: "01.flac", result: "recovery_damaged" }], sidecar: null, damaged: true }),
    ).toMatch(/Nothing was restored: the recovery information is damaged/);
  });

  it("words a scan's list in each state", () => {
    expect(scanCoversSentence(scanCovers({ state: "running", eligible: 2, written: 1 }))).toBe(
      "Writing covers: 1 written so far.",
    );
    expect(scanCoversSentence(scanCovers({ state: "done", eligible: 0, written: 2 }))).toBe(
      "2 covers written from the list of this scan.",
    );
    expect(scanCoversSentence(scanCovers({ state: "cancelled" }))).toBe("The covers list of this scan was discarded.");
    expect(scanCoversSentence(null)).toBeNull();
  });
});
