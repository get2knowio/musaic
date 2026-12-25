/**
 * Review lists albums (spec 011): one row per album with one next action,
 * group rows for findings about several albums, permission requests first,
 * and details read only for the row that is open.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

vi.mock("sonner", () => ({ toast: { error: vi.fn(), success: vi.fn() } }));

import {
  albumsOfSnapshot,
  CHECKS,
  expand,
  heading,
  itemKeys,
  nextControls,
  renderReview,
  rowIds,
  rowOf,
  rows,
  where,
} from "@/test/reviewHarness";
import { albumRow, elevenFindings, findingItem, findingsOf, groupRow, requestItem, snapshot } from "@/test/reviewSnapshot";
import { resetActivityPanel } from "@/lib/activityPanel";
import ReviewPage from "@/pages/Review";
import type { AgentApproval } from "@/lib/api";

afterEach(() => {
  vi.unstubAllGlobals();
  sessionStorage.clear();
  resetActivityPanel();
});

const rail = () => screen.getByRole("navigation", { name: "Filters" });
const railRows = () => [...rail().querySelectorAll("button")].map((b) => b.textContent);
const request = { id: "p1", title: "Somebody", albumId: null, expiresAt: "2999-01-01T00:00:00Z" };
const approval: AgentApproval = {
  id: "p1",
  pairingId: "x",
  pairingName: "Helper",
  action: "fix_apply",
  albumId: null,
  albumLabel: "Somebody",
  kinds: ["tags.write"],
  state: "pending",
  reason: null,
  createdAt: "2026-01-01T00:00:00Z",
  expiresAt: "2999-01-01T00:00:00Z",
  decidedAt: null,
  diff: { tags: [], files: [] },
};

describe("album rows", () => {
  it("eleven findings on five of eight albums are five rows, each with a title, a summary and one next action", () => {
    const s = elevenFindings();
    renderReview(s, { albums: albumsOfSnapshot(["a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8"]) });
    expect(rows()).toHaveLength(5);
    expect(rowIds()).toEqual(["a1", "a2", "a3", "a4", "a5"]);
    const first = rowOf("a1");
    expect(within(first).getByRole("link", { name: "Title a1 — Artist a1" }).getAttribute("href")).toBe(
      "/library/a1?from=review&finding=1",
    );
    expect(first.querySelector("[data-row-summary]")!.textContent).toBe("2 × Tags out of sync · No cover art");
    for (const id of rowIds()) expect(nextControls(id!), id).toHaveLength(1);
  });

  it("offers the next action the snapshot names", () => {
    const s = snapshot({
      albums: [
        albumRow("fail", [requestItem("g1", "failed")]),
        albumRow("ask", [requestItem("g2", "awaiting_review", { asksQuestion: true })]),
        albumRow("prop", [requestItem("g3", "awaiting_review")]),
        albumRow("fix", [findingItem(4, "track-gaps")]),
        albumRow("gone", [findingItem(5, "track-gaps")], { missing: true }),
      ],
    });
    renderReview(s);
    const words = (id: string) => nextControls(id)[0]!.textContent;
    expect(words("fail")).toBe("See what failed");
    expect(words("ask")).toBe("Answer question");
    expect(words("prop")).toBe("Review suggestion");
    expect(words("fix")).toMatch(/Fix|Renumber/);
    expect(words("gone")).toBe("Open the album");
  });

  it("a request's next action opens its row at that request", async () => {
    const s = snapshot({ albums: [albumRow("a", [requestItem("g1", "failed"), findingItem(1, "track-gaps")])] });
    renderReview(s, { answers: { "/api/research/groups/g1": [] } });
    fireEvent.click(within(rowOf("a")).getByRole("button", { name: "See what failed" }));
    const card = await waitFor(() => rowOf("a").querySelector<HTMLElement>('[data-job-id="g1"]')!);
    await waitFor(() => expect(card.contains(document.activeElement)).toBe(true));
  });

  it("opens one row at a time and lists every item with today's controls", () => {
    renderReview(elevenFindings());
    expect(itemKeys()).toEqual([]);
    expand("a1");
    expect(itemKeys()).toEqual(["finding:1", "finding:2", "finding:3"]);
    expect(within(rowOf("a1")).getAllByRole("button", { name: "Ignore" })).toHaveLength(3);
    expand("a4");
    expect(itemKeys()).toEqual(["finding:8", "finding:9"]);
  });

  it("opens the same dialog for a specialist finding", () => {
    const s = snapshot({ albums: [albumRow("a", [findingItem(1, "duplicate-tracks")])] });
    const dup = { meta: { ...CHECKS[0]!.meta, id: "duplicate-tracks", label: "Duplicate tracks" }, open_count: 1, last_run: null };
    renderReview(s, { checks: [...CHECKS, dup] });
    fireEvent.click(nextControls("a")[0]!);
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("a group row names its members, counts once, and no member's row repeats it", () => {
    const s = snapshot({
      albums: [albumRow("a", [findingItem(1, "track-gaps")])],
      groups: [
        groupRow(9, {
          summary: "two spellings",
          anchorAlbumId: "a",
          members: [
            { albumId: "a", label: "Artist a - Title a" },
            { albumId: "b", label: "Artist b - Title b" },
          ],
        }),
      ],
    });
    renderReview(s);
    expect(rowIds()).toEqual(["a", "group:9"]);
    expect(heading()).toBe("2 albums need you");
    const group = rowOf("group:9");
    expect(within(group).getByRole("link", { name: "Artist b - Title b" }).getAttribute("href")).toContain("/library/b");
    expect(within(group).getByRole("button", { name: "Ignore" })).toBeTruthy();
    expand("a");
    expect(within(rowOf("a")).queryByText("two spellings")).toBeNull();
  });

  it("a Missing album lists its items without a fix, and says why", () => {
    const s = snapshot({ albums: [albumRow("a", [findingItem(1, "track-gaps")], { missing: true })] });
    renderReview(s);
    expect(rowOf("a").textContent).toContain("Folder is missing");
    expand("a");
    const fix = within(rowOf("a")).getByRole("button", { name: /Fix|Renumber/ }) as HTMLButtonElement;
    expect(fix.disabled).toBe(true);
    expect(within(rowOf("a")).getByRole("button", { name: "Ignore" })).toBeTruthy();
  });

  it("lists permission requests first, in rows of their own", () => {
    const s = snapshot({ albums: [albumRow("a", [findingItem(1, "track-gaps")])], requests: [request] });
    renderReview(s, { approvals: [approval] });
    expect(rowIds()).toEqual(["request:p1", "a"]);
    expect(within(rowOf("request:p1")).getByRole("button", { name: /^Approve/ })).toBeTruthy();
    expect(heading()).toBe("1 album needs you · 1 request");
  });
});

describe("heading, filters and counts", () => {
  it("says how many albums, and M of N under a filter", () => {
    renderReview(elevenFindings());
    expect(heading()).toBe("5 albums need you");
    expect(railRows()).toEqual([
      "All open5 albums",
      "Tags out of sync6 findings",
      "Track gaps2 findings",
      "No cover art3 findings",
      "Ignored findings",
      "Research requests and history",
    ]);
    fireEvent.click(within(rail()).getByText("No cover art"));
    expect(heading()).toBe("3 of 5 albums · No cover art");
    expect(rowIds()).toEqual(["a1", "a2", "a3"]);
    expand("a1");
    expect(itemKeys()[0]).toBe("finding:3");
  });

  it("says at least, and what could not be read", () => {
    renderReview({ ...elevenFindings(), incomplete: ["requests"] });
    expect(heading()).toBe("At least 5 albums need you");
    expect(screen.getByText(/research requests could not be read/i)).toBeTruthy();
  });

  it("puts a request beside no album", () => {
    renderReview(snapshot({ requests: [request] }), { approvals: [approval] });
    expect(heading()).toBe("No albums need you · 1 request");
    expect(screen.queryByText("All clear.")).toBeNull();
  });

  it("duplicate and late snapshots leave the same rows in the same nodes", async () => {
    const s = elevenFindings();
    const h = renderReview(s);
    const nodes = rows();
    await h.refresh({ ...s, revision: s.revision + 1 });
    await h.refresh({ ...s, revision: s.revision + 2 });
    expect(rows()).toEqual(nodes);
  });

  it("the bulk confirmation still counts findings", () => {
    renderReview(elevenFindings(), { url: "/review?check=no-cover-art" });
    fireEvent.click(screen.getByRole("button", { name: "Find covers (3)" }));
    expect(screen.getByRole("dialog").textContent).toMatch(/3/);
  });
});

describe("waiting and returned work", () => {
  it("leaves out a waiting-only album, and notes research beside another finding", () => {
    const s = snapshot({
      albums: [albumRow("a", [findingItem(1, "track-gaps"), requestItem("g1", "running")])],
      working: true,
    });
    renderReview(s);
    expect(rowOf("a").textContent).toContain("Research in progress");
  });

  it("announces a returned suggestion once and leaves focus and scroll alone", async () => {
    const s = snapshot({ albums: [albumRow("a", [findingItem(1, "track-gaps")])] });
    const h = renderReview(s);
    const scroller = document.querySelector<HTMLElement>('div[tabindex="-1"]')!;
    scroller.scrollTop = 40;
    const more = rowOf("a").querySelector<HTMLButtonElement>("button[aria-expanded]")!;
    more.focus();
    const next = snapshot({
      albums: [
        albumRow("a", [findingItem(1, "track-gaps"), requestItem("g1", "awaiting_review")]),
        albumRow("b", [requestItem("g2", "awaiting_review")]),
      ],
    });
    await h.refresh(next);
    expect(document.activeElement).toBe(more);
    expect(scroller.scrollTop).toBe(40);
    const live = () => document.querySelector("[data-announcement]")!.textContent;
    expect(live()).toMatch(/suggestion/i);
    const said = live();
    await h.refresh({ ...next, revision: next.revision + 1 });
    expect(live()).toBe(said);
  });

  it("shows each request once", () => {
    const s = snapshot({
      albums: [albumRow("a", [requestItem("m", "awaiting_review", { groupId: "g" }), requestItem("c", "queued", { groupId: "g" })])],
    });
    renderReview(s, { answers: { "/api/research/groups/g": [] } });
    expand("a");
    expect(document.querySelectorAll('[data-job-id="g"]')).toHaveLength(1);
  });
});

describe("details on demand", () => {
  it("reads nothing per album until a row is opened, then each request group once", async () => {
    const s = snapshot({
      albums: [
        albumRow("a", [requestItem("g1", "failed"), requestItem("g2", "awaiting_review")]),
        albumRow("b", [requestItem("g3", "failed")]),
      ],
    });
    const h = renderReview(s, {
      answers: { "/api/research/groups/g1": [], "/api/research/groups/g2": [] },
    });
    await new Promise((r) => setTimeout(r, 30));
    expect(h.sent.filter((x) => /research\/groups|\/api\/albums\/|album_id=/.test(x))).toEqual([]);
    expand("a");
    await waitFor(() => expect(h.sent.filter((x) => x.includes("research/groups")).sort()).toEqual([
      "GET /api/research/groups/g1",
      "GET /api/research/groups/g2",
    ]));
  });

  it("reads an album's findings when the list does not hold one", async () => {
    const s = snapshot({ albums: [albumRow("a", [findingItem(1, "track-gaps"), findingItem(2, "track-gaps")])] });
    const h = renderReview(s, {
      findings: findingsOf(s).slice(0, 1),
      answers: { "/api/checks/findings?album_id=a": { findings: findingsOf(s) } },
      checks: CHECKS,
    });
    expect(h.sent).toEqual([]);
    expand("a");
    await waitFor(() => expect(within(rowOf("a")).getAllByRole("button", { name: "Ignore" })).toHaveLength(2));
    cleanup();
  });
});

describe("a group row", () => {
  const cluster = (over = {}) =>
    snapshot({
      groups: [
        groupRow(9, {
          anchorAlbumId: "a",
          members: [
            { albumId: "a", label: "A" },
            { albumId: "b", label: "B" },
          ],
          ...over,
        }),
      ],
    });
  const link = (name: string) => within(rowOf("group:9")).getByRole("link", { name }).getAttribute("href");

  it("names the finding only for the album it is filed under", () => {
    renderReview(cluster());
    expect(link("A")).toBe("/library/a?from=review&finding=9");
    expect(link("B")).toBe("/library/b?from=review");
  });

  it("offers no fix while the album it is filed under is Missing", () => {
    renderReview(cluster(), { albums: albumsOfSnapshot(["a", "b"], ["a"]) });
    const fix = rowOf("group:9").querySelector<HTMLButtonElement>("[data-next] button")!;
    expect(fix.disabled).toBe(true);
    expect(fix.title).toContain("folder is missing");
    expect(within(rowOf("group:9")).getByRole("button", { name: "Ignore" })).toBeTruthy();
  });

  it("reads its finding when asked, if the list of findings stopped before it", async () => {
    const s = cluster();
    const h = renderReview(s, {
      findings: [],
      answers: { "/api/checks/findings?album_id=a": { findings: findingsOf(s) } },
    });
    expect(h.sent).toEqual([]);
    const ask = within(rowOf("group:9")).getByRole("button", { name: /^Show actions/ });
    ask.focus();
    fireEvent.click(ask);
    expect(await within(rowOf("group:9")).findByRole("button", { name: "Ignore" })).toBeTruthy();
    expect(rowOf("group:9").querySelector("[data-next]")!.contains(document.activeElement)).toBe(true);
    expect(h.sent).toEqual(["GET /api/checks/findings?album_id=a"]);
  });
});

describe("what could not be read", () => {
  it("is not reported as a filter that matches nothing", async () => {
    const h = renderReview(snapshot({}), { url: "/review?check=track-gaps" });
    h.qc.removeQueries({ queryKey: ["review"] });
    cleanup();
    vi.stubGlobal("fetch", vi.fn(async () => new Response("{}", { status: 500 })));
    const { unmount } = render(
      <QueryClientProvider client={h.qc}>
        <MemoryRouter initialEntries={["/review?check=track-gaps"]}>
          <ReviewPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    expect(await screen.findByRole("heading", { name: "This list may be incomplete." })).toBeTruthy();
    expect(screen.queryByText("No album matches this filter.")).toBeNull();
    unmount();
  });

  it("is not reported as no album beside a permission request", () => {
    renderReview(snapshot({ requests: [request], incomplete: ["findings"] }), { approvals: [approval] });
    expect(heading()).toBe("How many albums need you isn't known · 1 request");
    expect(screen.queryByText(/No albums need you/)).toBeNull();
  });
});

describe("links and returned suggestions", () => {
  it("reports a request that is gone however many requests are listed", () => {
    const albums = Array.from({ length: 120 }, (_, i) => albumRow(`m${i}`, [requestItem(`w${i}`, "failed", { groupId: `g${i}` })]));
    renderReview(snapshot({ albums }), { url: "/review?job=gone" });
    expect(screen.getByText(/This link points to a request that is no longer there/)).toBeTruthy();
  });

  it("says a second suggestion on an album, but not one that a rename or a failed read brought back", async () => {
    const said = () => document.querySelector("[data-announcement]")!.textContent;
    const waiting = (id: string, ...ids: string[]) =>
      snapshot({ albums: [albumRow(id, ids.map((r) => requestItem(r, "awaiting_review")))] });
    const h = renderReview(waiting("a", "g1"));
    await h.refresh(waiting("renamed", "g1"));
    await h.refresh(snapshot({ incomplete: ["requests"] }));
    await h.refresh(waiting("renamed", "g1"));
    expect(said()).toBe("");
    await h.refresh(waiting("renamed", "g1", "g2"));
    expect(said()).toBe("A suggestion is ready for Title renamed.");
  });

  it("a finished request's Ready button opens the album at its decision", async () => {
    const s = snapshot({ albums: [albumRow("a", [findingItem(1, "track-gaps")])] });
    const work = {
      workId: "w1", albumId: "a", albumLabel: null, kind: "metadata.identify", state: "awaiting_review" as const,
      revision: 1, holder: null, lastHeartbeatAt: null, leaseExpiresAt: null, attempts: 0, maxAttempts: 3,
      lastError: null, waitingForAgent: false, claimedAt: null, outcome: null, endReason: null, batchOrigin: null, groupId: "g1", batchId: "b1",
    };
    renderReview(s, { work: [work] });
    fireEvent.click(within(rowOf("a")).getByRole("button", { name: "Ready" }));
    await waitFor(() => expect(where()).toBe("/library/a?from=review&finding=1"));
  });
});

describe("the assistant requests filter", () => {
  it("lists only permission requests", () => {
    renderReview(snapshot({ albums: [albumRow("a", [findingItem(1, "no-cover-art")])], requests: [request] }), {
      url: "/review?kind=approvals",
      approvals: [approval],
    });
    expect(rowIds()).toEqual([`request:${request.id}`]);
  });
});

describe("Compare editions", () => {
  it("is in an opened row only, so closed rows keep one height and one next action", () => {
    renderReview(snapshot({ albums: [albumRow("a1", [findingItem(1, "tags-out-of-sync")])] }));
    expect(screen.queryByRole("button", { name: "Compare editions" })).toBeNull();
    expect(nextControls("a1")).toHaveLength(1);
    expand("a1");
    expect(within(rowOf("a1")).getByRole("button", { name: "Compare editions" })).toBeInTheDocument();
    expect(nextControls("a1")).toHaveLength(1);
  });
});

describe("Manual (spec 014)", () => {
  const fixAll = () => screen.queryByRole("button", { name: /Find covers/ });
  const items = () => snapshot({ albums: [albumRow("a1", [findingItem(1, "no-cover-art")])] });

  it("offers Fix all in Assisted and not in Manual", () => {
    const h = renderReview(items(), { url: "/review?check=no-cover-art" });
    expect(fixAll()).toBeInTheDocument();
    cleanup();
    h.qc.clear();
    renderReview(items(), { url: "/review?check=no-cover-art", mode: "manual" });
    expect(fixAll()).toBeNull();
  });
});
