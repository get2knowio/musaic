/**
 * The Review page over a seeded snapshot, with the lists its controls read,
 * a recording `fetch` and the navigation's entry beside it.
 */
/* eslint-disable react-refresh/only-export-components -- a test helper */
import { useEffect } from "react";
import { act, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes, useLocation, useNavigate } from "react-router-dom";
import { vi } from "vitest";

import ReviewPage from "@/pages/Review";
import Sidebar from "@/components/Sidebar";
import ActivityPanel from "@/components/ActivityPanel";
import { makeAlbum } from "@/test/fixtures";
import { findingsOf } from "@/test/reviewSnapshot";
import type { ReviewSnapshot } from "@/lib/reviewSnapshot";
import type { Album, CheckMeta, CheckSummary, Finding } from "@/lib/types";
import type { AgentApproval, DelegatedWorkItem } from "@/lib/api";

const meta = (id: string, label: string, bulk: string | null = null): CheckMeta => ({
  id,
  label,
  description: `${label} description`,
  category: "metadata",
  cost: "cheap",
  runs_during_scan: true,
  fix_kind: "deterministic",
  bulk_action_label: bulk,
});

export const CHECKS: CheckSummary[] = [
  { meta: meta("tags-out-of-sync", "Tags out of sync"), open_count: 5, last_run: null },
  { meta: meta("track-gaps", "Track gaps"), open_count: 3, last_run: null },
  { meta: meta("no-cover-art", "No cover art", "Find covers"), open_count: 3, last_run: null },
  { meta: meta("inconsistent-artist-sort", "Inconsistent artist sort"), open_count: 1, last_run: null },
];

export const albumsOfSnapshot = (ids: string[], missing: string[] = []): Album[] =>
  ids.map((id) =>
    makeAlbum({
      id,
      title: `Title ${id}`,
      missing_since: missing.includes(id) ? "2026-01-02T00:00:00Z" : null,
    }),
  );

export interface Harness {
  qc: QueryClient;
  /** Every request made, as "METHOD url". */
  sent: string[];
  /** Put a newer snapshot in the cache, as a refresh would. */
  refresh: (s: ReviewSnapshot, findings?: Finding[]) => Promise<void>;
  navigate: (to: string) => void;
}

export interface HarnessOptions {
  url?: string;
  findings?: Finding[];
  checks?: CheckSummary[];
  albums?: Album[];
  approvals?: AgentApproval[];
  work?: DelegatedWorkItem[];
  /** The cleanup mode the settings hold (spec 014). */
  mode?: "assisted" | "manual";
  /** Answers by path; everything else is 404. */
  answers?: Record<string, unknown>;
}

function Where() {
  const l = useLocation();
  return <div data-testid="where">{l.pathname + l.search}</div>;
}

const router: { go: (to: string) => void } = { go: () => {} };
function Nav() {
  const navigate = useNavigate();
  useEffect(() => {
    router.go = (to) => navigate(to);
  }, [navigate]);
  return null;
}

export function renderReview(s: ReviewSnapshot, opts: HarnessOptions = {}): Harness {
  const sent: string[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      sent.push(`${method} ${String(url)}`);
      const body = opts.answers?.[String(url)];
      if (body instanceof Response) return body.clone();
      return new Response(JSON.stringify(body ?? { detail: "no" }), {
        status: body === undefined ? 404 : 200,
        headers: { "content-type": "application/json" },
      });
    }),
  );
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const ids = [
    ...s.albums.map((a) => a.albumId),
    ...s.groups.flatMap((g) => g.members.map((m) => m.albumId)),
  ];
  qc.setQueryData(["review"], s);
  qc.setQueryData(["checks"], opts.checks ?? CHECKS);
  qc.setQueryData(["findings"], opts.findings ?? findingsOf(s));
  qc.setQueryData(["jobs"], []);
  qc.setQueryData(["jobs", "queueState"], { running: 0, queued: 0, clearable: 0, clearable_failed: 0 });
  qc.setQueryData(["agent", "approvals", "pending"], opts.approvals ?? []);
  qc.setQueryData(["research", "work"], opts.work ?? []);
  qc.setQueryData(["research", "batches"], []);
  qc.setQueryData(["check-sweep-status"], { status: "idle" });
  qc.setQueryData(["settings"], { cleanup_mode: opts.mode ?? "assisted" });
  qc.setQueryData(
    ["albums-snapshot"],
    opts.albums ?? albumsOfSnapshot(ids, s.albums.filter((a) => a.missing).map((a) => a.albumId)),
  );
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[opts.url ?? "/review"]}>
        <Nav />
        <Sidebar />
        <Where />
        <ActivityPanel />
        <Routes>
          <Route path="/review" element={<ReviewPage />} />
          <Route path="/library/:albumId" element={<div>ALBUM PAGE</div>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return {
    qc,
    sent,
    refresh: async (next, findings) => {
      await act(async () => {
        qc.setQueryData(["findings"], findings ?? findingsOf(next));
        qc.setQueryData(["review"], next);
        await new Promise((r) => setTimeout(r, 10));
      });
    },
    navigate: (to) => act(() => router.go(to)),
  };
}

export const rows = () => [...document.querySelectorAll<HTMLElement>("[data-review-row]")];
export const rowIds = () => rows().map((r) => r.dataset.reviewRow);
export const rowOf = (id: string) => document.querySelector<HTMLElement>(`[data-review-row="${id}"]`)!;
export const itemKeys = () =>
  [...document.querySelectorAll<HTMLElement>("[data-review-item]")].map((e) => e.dataset.reviewItem);
export const heading = () => document.querySelector("[data-review-summary]")!.textContent;
export const nextControls = (id: string) => [
  ...rowOf(id).querySelectorAll<HTMLElement>("[data-next] > a, [data-next] > button, [data-next] > div > button"),
];
export const expand = (id: string) => {
  const more = rowOf(id).querySelector<HTMLButtonElement>("button[aria-expanded]")!;
  act(() => more.click());
};
export const where = () => screen.getByTestId("where").textContent;
