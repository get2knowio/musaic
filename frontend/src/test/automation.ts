/** Invented answers of the automation routes (spec 020). */
import type {
  AutomationPreview,
  AutomationRun,
  AutomationRunAlbum,
  AutomationRunDetail,
  AutomationStatus,
  ScanAutomation,
} from "@/lib/types";

export const RULE = { id: "unique-release", version: 1, name: "Confirm a uniquely evidenced release" };

export const automationStatus = (over: Partial<AutomationStatus> = {}): AutomationStatus => ({
  mode: "intelligent",
  rule: RULE,
  status: "not_activated",
  researchAfterScan: false,
  ...over,
});

export const preview = (over: Partial<AutomationPreview> = {}): AutomationPreview => ({
  rule: RULE,
  digest: "d1",
  eligible: 3,
  excluded: { confirmed: 2, rejected: 1, priorDecision: 0, openRequest: 0, missing: 1, held: 0 },
  timing: ["after_scan", "run_now"],
  effects: ["confirms_match_in_catalog"],
  never: ["writes_music_files", "writes_artwork", "renames_or_moves", "replaces_a_choice", "uses_an_assistant"],
  lookups: ["musicbrainz"],
  stops: ["pause", "mode_change", "library_change", "restore", "rule_change"],
  ...over,
});

const COUNTS = {
  confirmed: 0,
  wouldConfirm: 0,
  notUnique: 0,
  incomplete: 0,
  noFit: 0,
  excluded: 0,
  gone: 0,
  couldNotEvaluate: 0,
  changed: 0,
  pending: 0,
};

export const counts = (over: Partial<typeof COUNTS> = {}) => ({ ...COUNTS, ...over });

export const run = (over: Partial<AutomationRun> = {}): AutomationRun => ({
  id: "r1",
  kind: "scan",
  scanId: "s1",
  state: "done",
  counts: counts({ confirmed: 1, notUnique: 1 }),
  createdAt: "2030-01-02T10:00:00Z",
  ...over,
});

export const runAlbum = (over: Partial<AutomationRunAlbum> = {}): AutomationRunAlbum => ({
  albumId: "a1",
  title: "Lantern",
  artist: "The Vessels",
  outcome: "confirmed",
  release: { id: "rel1", title: "Lantern", date: "1999-03-02", country: "GB", labels: ["Harbor"] },
  agreed: ["artist", "album_title", "track_count", "track_titles", "durations"],
  compared: { releases: 3, tracks: 10 },
  decidedAt: "2030-01-02T10:00:05Z",
  ...over,
});

export const runDetail = (
  albums: AutomationRunAlbum[],
  over: Partial<AutomationRunDetail> = {},
): AutomationRunDetail => ({ ...run(), albums, ...over });

export const scanAutomation = (over: Partial<ScanAutomation> = {}): ScanAutomation => ({
  runId: "r1",
  state: "done",
  confirmed: 1,
  notConfirmed: 2,
  ...over,
});
