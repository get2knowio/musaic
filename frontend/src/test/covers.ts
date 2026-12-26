/** Invented answers of the cover rule's routes (spec 021). */
import type {
  CoverRulePreview,
  CoverRuleStatus,
  CoverRun,
  CoverRunAlbum,
  CoverRunDetail,
  ScanCovers,
} from "@/lib/types";

export const COVER_RULE = {
  id: "add-missing-front-cover",
  version: 1,
  name: "Add missing covers with verified recovery",
  digest: "r1",
};

export const coverStatus = (over: Partial<CoverRuleStatus> = {}): CoverRuleStatus => ({
  state: "off",
  mode: "assisted",
  rule: COVER_RULE,
  recovery: { bytes: 0, runs: 0 },
  lists: [],
  ...over,
});

export const coverPreview = (over: Partial<CoverRulePreview> = {}): CoverRulePreview => ({
  rule: COVER_RULE,
  digest: "d1",
  eligibility: ["present", "chosen_release", "no_art", "no_cover_file"],
  evidence: ["front_image_of_exact_release", "converted_to_jpeg", "verified_by_digest"],
  effects: ["embeds_front_picture_in_every_track", "writes_cover_jpg_in_album_folder"],
  recovery: ["stored_before_first_write", "kept_in_config_folder", "restores_only_unchanged_files"],
  timing: ["after_scan", "prepare_now", "writes_only_after_approval"],
  never: ["writes_before_approval", "replaces_or_removes_art", "changes_other_tags"],
  limits: ["not_every_change_can_be_restored", "a_file_edited_since_is_left_as_it_is"],
  stops: ["pause", "turn_off", "mode_manual", "database_restore"],
  reasons: [
    { code: "embedded_art", text: "A track already carries a picture." },
    { code: "cover_file_present", text: "The folder already has a cover, folder or front image." },
  ],
  recoveryLocation: "/config/cover-runs",
  ...over,
});

const COUNTS = {
  eligible: 0,
  leftOut: 0,
  written: 0,
  partlyDone: 0,
  restored: 0,
  partlyRestored: 0,
  gone: 0,
  pending: 0,
};

export const coverCounts = (over: Partial<typeof COUNTS> = {}) => ({ ...COUNTS, ...over });

export const coverRun = (over: Partial<CoverRun> = {}): CoverRun => ({
  id: "c1",
  kind: "scan",
  scanId: "s1",
  scope: null,
  state: "awaiting_approval",
  counts: coverCounts({ eligible: 2, leftOut: 1 }),
  here: true,
  restorable: false,
  recoveryBytes: 0,
  recoveryDiscarded: false,
  createdAt: "2030-01-02T10:00:00Z",
  endedAt: null,
  ...over,
});

export const coverAlbum = (over: Partial<CoverRunAlbum> = {}): CoverRunAlbum => ({
  albumId: "a1",
  title: "Lantern",
  artist: "The Vessels",
  outcome: "eligible",
  reason: null,
  releaseMbid: "00000000-0000-4000-8000-000000000001",
  hasImage: true,
  tracks: 2,
  recoveryBytes: 2048,
  libraryBytes: 3 * 1024 * 1024,
  files: [],
  sidecar: null,
  ...over,
});

export const coverList = (albums: CoverRunAlbum[], over: Partial<CoverRunDetail> = {}): CoverRunDetail => ({
  ...coverRun(),
  albums,
  digest: "list1",
  free: { recoveryBytes: 10 * 1024 * 1024, libraryBytes: 2 * 1024 * 1024 * 1024 },
  ...over,
});

export const LISTED = [
  coverAlbum(),
  coverAlbum({ albumId: "a2", title: "Twins", releaseMbid: "00000000-0000-4000-8000-000000000002" }),
  coverAlbum({
    albumId: "a3",
    title: "Painted",
    outcome: "left_out",
    reason: "embedded_art",
    hasImage: false,
    tracks: 0,
    recoveryBytes: 0,
    libraryBytes: 0,
  }),
];

export const scanCovers = (over: Partial<ScanCovers> = {}): ScanCovers => ({
  runId: "c1",
  state: "awaiting_approval",
  eligible: 1,
  written: 0,
  leftOut: 5,
  ...over,
});
