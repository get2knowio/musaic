/** Night Drive's held editions and plans, and a `fetch` that serves them. */
import { createElement, type ReactNode } from "react";
import { render } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { vi } from "vitest";

import AlbumChangesDialog from "@/components/AlbumChangesDialog";
import type { ChangesSource } from "@/lib/albumChanges";
import { useLibraryEventsStream } from "@/hooks/useLibraryEventsStream";
import { makeAlbum } from "@/test/fixtures";
import type {
  AlbumSave,
  ChangePlan,
  Edition,
  EditionComparison,
  HeldEditions,
  PlanChange,
  SaveState,
  SaveStep,
} from "@/lib/types";

export const comparison = (extra: Partial<EditionComparison> = {}): EditionComparison => ({
  reading: "complete",
  reasons: [],
  paired: [{ file: "01 - Dusk.flac", disc: 1, number: 1, title_differs: false, duration_diff_ms: 0 }],
  missing_on_disk: [],
  extra_on_disk: [],
  disc_counts: [{ disc: 1, edition: 1, files: 1 }],
  unknown: [],
  ...extra,
});

export const edition = (id: string, extra: Partial<Edition> = {}): Edition => ({
  release_id: id,
  group_id: "g",
  title: "Night Drive",
  artist: "Invented",
  date: "1999-03-01",
  country: "GB",
  format: "CD",
  labels: ["Lamp"],
  catalog_numbers: ["LMP 1"],
  barcode: "123",
  tracklist_complete: true,
  matches_hint: false,
  tracks: [{ disc: 1, number: 1, position: 1, title: "Dusk", duration_ms: 181000 }],
  art: { state: "none", reason: null },
  comparison: comparison(),
  ...extra,
});

export const ORIGINAL = edition("r1");
export const REISSUE = edition("r2", {
  date: "2011-05-02",
  country: null,
  art: { state: "held", reason: null },
  tracks: [
    { disc: 1, number: 1, position: 1, title: "Dusk", duration_ms: 181000 },
    { disc: 1, number: 2, position: 2, title: "Tail Lights", duration_ms: null },
  ],
  comparison: comparison({
    reading: "incomplete_copy",
    reasons: [{ code: "missing_from_end", count: 1 }],
    missing_on_disk: [{ disc: 1, number: 2, title: "Tail Lights" }],
    unknown: ["country"],
  }),
});

export const held = (extra: Partial<HeldEditions> = {}): HeldEditions => ({
  album_id: "a1",
  presence: "present",
  files: [{ file: "01 - Dusk.flac", disc: null, number: 1, title: "Dusk", duration_s: 181 }],
  stored_match: { group_id: "g", release_id: null },
  compared_with: null,
  owned_by_stored_match: null,
  multi_disc: false,
  research_waiting: false,
  editions: [ORIGINAL, REISSUE],
  indistinguishable: [],
  revision: 1,
  looked_up_at: "2026-01-02T00:00:00Z",
  truncated: null,
  ...extra,
});

export const NOTHING = held({ editions: [], revision: 0, looked_up_at: null });

export const change = (id: string, extra: Partial<PlanChange> = {}): PlanChange => ({
  id,
  kind: "tag",
  group: "verified",
  reason: null,
  file: null,
  field: "title",
  old: "Old title",
  new: "Night Drive",
  files: [],
  cover: null,
  source: "edition",
  certainty: "likely",
  marks: ["overwrite"],
  effects: [],
  requires: [],
  inseparable: null,
  ticked: true,
  ...extra,
});

export const APPROVAL = { library: "l", files: "f", settings: "s", evidence: "e", selection: "x" };

export const plan = (release: string, changes: PlanChange[], extra: Partial<ChangePlan> = {}): ChangePlan => ({
  album_id: "a1",
  release_id: release,
  presence: "present",
  folder: "Invented - Night Drive [FLAC]",
  kinds: ["match", "tags", "cover", "files"],
  derived_from: "d1",
  changes,
  removed: [],
  approval: APPROVAL,
  effects: { catalog: 0, tags: 0, names: 0, beside: 0 },
  blocked: null,
  unfinished_save: null,
  ...extra,
});

export interface Sent {
  method: string;
  url: string;
  body: unknown;
}

type Answer = unknown | Response | Promise<Response> | ((sent: Sent) => unknown);

export const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

export interface World {
  sent: Sent[];
  /** By "METHOD path"; change them as a test goes. */
  answers: Record<string, Answer>;
  calls: (method: string, path: string) => Sent[];
}

export const HELD = "GET /api/albums/a1/editions";
export const LOOK_UP = "POST /api/albums/a1/editions/look-up";
export const PREVIEW = "POST /api/albums/a1/editions/preview";
export const ART = "POST /api/albums/a1/editions/art";
export const APPROVE = "POST /api/albums/a1/saves";
export const CURRENT = "GET /api/albums/a1/saves/current";

export const step = (id: string, extra: Partial<SaveStep> = {}): SaveStep => ({
  id,
  group: "tags",
  file: "01 - Dusk.flac",
  change_ids: ["title"],
  summary: { field: "title", old: "Old title", new: "Night Drive" },
  outcome: null,
  reason: null,
  ...extra,
});

export const save = (state: SaveState, steps: SaveStep[] = [step("s1")], extra: Partial<AlbumSave> = {}): AlbumSave => ({
  save_id: "s_1",
  album_id: "a1",
  album: { title: "Night Drive", artist: "Invented" },
  state,
  mode: "assisted",
  approved_at: "2026-01-02T00:00:00Z",
  finished_at: null,
  other_library: false,
  dismissed: false,
  counts: { confirmed: 0, skipped: 0, failed: 0, unverified: 0, pending: 0 },
  steps,
  ...extra,
});

export function serve(answers: Record<string, Answer>): World {
  const world: World = {
    sent: [],
    answers: {
      "GET /api/albums": { albums: [makeAlbum({ id: "a1", title: "Night Drive" })] },
      [CURRENT]: { save: null },
      ...answers,
    },
    calls: (method, path) => world.sent.filter((s) => s.method === method && s.url === path),
  };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = typeof init?.body === "string" ? JSON.parse(init.body) : init?.body;
      const sent = { method, url: String(url), body };
      world.sent.push(sent);
      let answer = world.answers[`${method} ${String(url)}`];
      if (typeof answer === "function") answer = (answer as (s: Sent) => unknown)(sent);
      if (answer === undefined) return json({ detail: "not found" }, 404);
      const settled = await answer;
      return settled instanceof Response ? settled.clone() : json(settled);
    }),
  );
  return world;
}

function Stream({ children }: { children: ReactNode }) {
  useLibraryEventsStream();
  return children;
}

export function open(albumId = "a1", onClose: () => void = () => {}, source?: ChangesSource) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const view = (id: string | null) =>
    createElement(
      QueryClientProvider,
      { client: qc },
      createElement(
        MemoryRouter,
        null,
        createElement(Stream, null, createElement(AlbumChangesDialog, { albumId: id, source, onClose })),
      ),
    );
  const utils = render(view(albumId));
  return { ...utils, qc, show: (id: string | null) => utils.rerender(view(id)) };
}
