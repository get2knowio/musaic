/** A failed request can be read in full and reached by keyboard (FR-029 to
 *  FR-031), for a history record and for a delegated card. */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";

vi.mock("sonner", () => ({ toast: { error: vi.fn(), warning: vi.fn() } }));

import { JobRow } from "./JobRow";
import { makeJob } from "@/test/fixtures";
import type { Job, JobResult } from "@/lib/types";

const ERROR = `The release could not be identified: ${"a-very-long-unbroken-token/".repeat(8)} end of the error`;
const HINT = `Look for the 1962 mono pressing, ${"not the later reissue, ".repeat(10)}end of the hint`;
const delegated = { delegated: true } as unknown as JobResult;

const history = (over: Partial<Job> = {}) =>
  makeJob({
    id: "j1",
    album_id: "a1",
    album_title: "Some Album",
    status: "failed",
    error: ERROR,
    hint: HINT,
    ...over,
  });

beforeEach(() => vi.stubGlobal("fetch", vi.fn(async () => Response.json([]))));
afterEach(() => vi.unstubAllGlobals());

function Where() {
  return <div data-testid="where">{useLocation().pathname}</div>;
}

function show(job: Job, highlight = false) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["research", job.id], []);
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/review"]}>
        <Where />
        <Routes>
          <Route path="*" element={<JobRow job={job} onRequestDelete={vi.fn()} highlight={highlight} />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return document.querySelector<HTMLElement>(`[data-job-id="${job.id}"]`)!;
}

describe.each<[string, Partial<Job>]>([
  ["a history record", {}],
  ["a delegated card", { result: delegated }],
])("%s", (_name, over) => {
  it("shows the whole error and hint, never truncated", () => {
    show(history(over));
    for (const text of [ERROR, HINT]) {
      const el = screen.getByText((_, node) => !!node?.textContent?.includes(text) && node.children.length === 0);
      expect(el.closest(".truncate")).toBeNull();
      expect(el.className).toContain("break-words");
    }
  });

  it("names the album with a link", () => {
    show(history(over));
    expect(screen.getByRole("link", { name: "Some Album" }).getAttribute("href")).toBe("/library/a1");
  });

  it("can take focus and shows a highlight", () => {
    const row = show(history(over), true);
    expect(row.tabIndex).toBe(-1);
    expect(row.className).toContain("bg-accent-soft");
  });
});

describe("a history record", () => {
  it("has no pointer-only action: the row does nothing, its link and buttons do", () => {
    const row = show(history({ status: "completed", error: null }));
    fireEvent.click(row);
    expect(screen.getByTestId("where").textContent).toBe("/review");
    expect(row.className).not.toContain("cursor-pointer");
    fireEvent.click(screen.getByRole("link", { name: "Some Album" }));
    expect(screen.getByTestId("where").textContent).toBe("/library/a1");
  });

  it("puts its controls in reading order", () => {
    const row = show(history({ result: { failure_excerpt: "said things" } as unknown as JobResult }));
    const names = [...row.querySelectorAll("a, button")].map((el) => el.getAttribute("aria-label") ?? el.textContent);
    expect(names).toEqual(["Some Album", expect.stringContaining("transcript"), "Remove from history"]);
    for (const el of row.querySelectorAll<HTMLElement>("a, button")) expect(el.tabIndex).toBe(0);
  });
});
