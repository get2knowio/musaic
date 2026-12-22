/** The album panel links each finding straight to it in Review, and never to
 *  a library-wide action (FR-025, FR-026). */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

import FindingsSection from "./FindingsSection";
import { makeAlbum } from "@/test/fixtures";
import type { CheckSummary, Finding } from "@/lib/types";

const finding = (id: number, check_id: string, summary: string): Finding => ({
  id,
  check_id,
  album_id: "a1",
  severity: "warn",
  summary,
  detail: null,
  first_seen_at: "2026-01-01T00:00:00Z",
  last_seen_at: "2026-01-01T00:00:00Z",
  resolved_at: null,
  ignored_at: null,
  ignored_reason: null,
});

const checks: CheckSummary[] = [
  {
    meta: {
      id: "track-gaps",
      label: "Track gaps",
      description: "",
      category: "metadata",
      cost: "cheap",
      runs_during_scan: true,
      fix_kind: "ai-job",
      bulk_action_label: "Renumber all",
    },
    open_count: 9,
    last_run: null,
  },
];

beforeEach(() => vi.stubGlobal("fetch", vi.fn(async () => Response.json({}, { status: 404 }))));
afterEach(() => vi.unstubAllGlobals());

function show() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["findings"], [finding(1, "track-gaps", "first gap"), finding(2, "track-gaps", "second gap")]);
  qc.setQueryData(["checks"], checks);
  qc.setQueryData(["jobs"], []);
  qc.setQueryData(["research", "work"], []);
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <FindingsSection album={makeAlbum({ id: "a1" })} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const href = (el: HTMLElement) => el.getAttribute("href")!;

describe("links from the album panel to Review", () => {
  it("opens each finding in Review, named for its finding", () => {
    show();
    expect(href(screen.getByRole("link", { name: "Open in Review: first gap" }))).toBe(
      "/review?check=track-gaps&album=a1&finding=1",
    );
    expect(href(screen.getByRole("link", { name: "Open in Review: second gap" }))).toBe(
      "/review?check=track-gaps&album=a1&finding=2",
    );
  });

  it("keeps the album on check labels, and offers no bulk fix or albumless Review link", () => {
    show();
    for (const label of screen.getAllByRole("link", { name: "Track gaps" })) {
      expect(href(label)).toBe("/review?check=track-gaps&album=a1");
    }
    expect(screen.queryByText(/Bulk fix/)).toBeNull();
    const toReview = screen.getAllByRole("link").filter((l) => href(l).startsWith("/review"));
    expect(toReview.length).toBeGreaterThan(0);
    for (const l of toReview) expect(href(l)).toContain("album=a1");
    expect(within(document.body).queryByTitle("Bulk-fix similar findings across the library")).toBeNull();
  });
});
