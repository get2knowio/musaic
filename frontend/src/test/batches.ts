/** A prepared batch and its run, as the server answers them (spec 016). */
import type { AlbumBatch, AlbumBatchDetail, BatchMember, BatchPage, BatchResult, BatchTotals } from "@/lib/types";

export const totals = (albums: number, changes: number, music: number, covers: number, digest = "d1"): BatchTotals => ({
  albums,
  changes,
  music_files: music,
  cover_files: covers,
  digest,
});

export function member(id: string, title: string, kinds: ("match" | "cover")[], over: Partial<BatchMember> = {}): BatchMember {
  return {
    album_id: id,
    artist: `Artist ${title}`,
    title,
    tracks: 8,
    editions_compared: true,
    listed_in_review: true,
    changes: kinds.map((kind) => ({
      id: `${id}:${kind}`,
      kind,
      included: true,
      release_title: title,
      music_files: kind === "cover" ? 8 : 0,
      cover_files: kind === "cover" ? 1 : 0,
    })),
    ...over,
  };
}

/** The acceptance data's batch: five changes on four albums. */
export function acceptance(over: Partial<BatchPage> = {}): BatchPage {
  return {
    id: "b1",
    scope: { kind: "all", filter: null, label: "All matching" },
    member_count: 4,
    new_items_in_review: false,
    not_listed: 1,
    totals: totals(4, 5, 16, 2),
    left_out: [],
    left_out_more: 0,
    offset: 0,
    limit: 50,
    members: [
      member("bu", "Burn Bright", ["match"]),
      member("ho", "Horizon", ["match"], { listed_in_review: false }),
      member("su", "Sunday", ["cover"]),
      member("ti", "Tides", ["match", "cover"]),
    ],
    ...over,
  };
}

export function batchRun(over: Partial<AlbumBatch> = {}): AlbumBatch {
  return {
    batch_id: "b1",
    scope: { kind: "all", filter: null, label: "All matching" },
    state: "running",
    started_at: "2026-01-01T00:00:00Z",
    ended_at: null,
    dismissed: false,
    other_library: false,
    resolved: false,
    totals: totals(4, 5, 16, 2),
    member_count: 4,
    left_out_count: 0,
    counts: {},
    ...over,
  };
}

export const result = (id: string, title: string, over: Partial<BatchResult> = {}): BatchResult => ({
  album_id: id,
  artist: `Artist ${title}`,
  title,
  changes: ["match"],
  outcome: "saved",
  reason: null,
  save_id: `s-${id}`,
  ...over,
});

export const batchDetail = (members: BatchResult[], over: Partial<AlbumBatch> = {}): AlbumBatchDetail => ({
  ...batchRun({ member_count: members.length, ...over }),
  members,
  excluded: [],
  left_out: [],
});
