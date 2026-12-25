/**
 * Review (#325): one inbox of open findings of every severity, proposed
 * changes and failed jobs, most pressing first; one neutral Sidebar badge
 * with the header's count; optional check, type and album filters; jobs in
 * progress, job history and ignored findings beside it and never counted;
 * the old Needs attention, Health and Jobs links; Back from an album.
 * Checks run on their own, so there is no "Check now". Fix is disabled on
 * a finding whose album is Missing.
 */
import { afterEach, describe, it, expect, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Link, MemoryRouter, Route, Routes, useLocation, useNavigate } from "react-router-dom";

vi.mock("sonner", () => ({ toast: { error: vi.fn(), success: vi.fn() } }));

import ReviewPage from "@/pages/Review";
import { acceptance, totals } from "@/test/batches";
import ActivityPanel from "@/components/ActivityPanel";
import { useActivityLinks } from "@/hooks/useActivityLinks";
import { resetActivityPanel } from "@/lib/activityPanel";
import { AttentionRedirect, HealthRedirect, JobsRedirect } from "@/pages/reviewRedirects";
import { legacyAttentionSearch, reviewUrl } from "@/lib/reviewLinks";
import { resetBulkRuns } from "@/lib/bulkRuns";
import Sidebar from "@/components/Sidebar";
import { FINDINGS_LIST_LIMIT } from "@/lib/sourceState";
import { makeAlbum, makeJob } from "@/test/fixtures";
import { albumRow, findingItem, requestItem, snapshot, snapshotOf } from "@/test/reviewSnapshot";
import type { CheckMeta, CheckSummary, Finding, Job } from "@/lib/types";
import type { DelegatedWorkItem } from "@/lib/api";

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

const summaries: CheckSummary[] = [
  { meta: meta("track-gaps", "Track gaps"), open_count: 3, last_run: null },
  { meta: meta("no-cover-art", "No cover art", "Find covers"), open_count: 1, last_run: null },
];

const finding = (id: number, over: Partial<Finding> = {}): Finding => ({
  id,
  check_id: "track-gaps",
  album_id: "present",
  severity: "warn",
  summary: `gap ${id}`,
  detail: null,
  first_seen_at: "2026-01-01T00:00:00Z",
  last_seen_at: "2026-01-01T00:00:00Z",
  resolved_at: null,
  ignored_at: null,
  ignored_reason: null,
  ...over,
});

const job = (id: string, status: Job["status"], over: Partial<Job> = {}): Job =>
  makeJob({ id, status, album_id: "present", album_title: `Album ${id}`, job_type: "metadata", ...over });

const findings: Finding[] = [
  finding(1),
  finding(2, { severity: "error", album_id: "gone" }),
  finding(3, { severity: "info", summary: "just so you know" }),
  finding(4, { ignored_at: "2026-01-02T00:00:00Z", summary: "ignored one" }),
  finding(5, { check_id: "no-cover-art", summary: "no cover" }),
];
const jobs: Job[] = [
  job("proposed", "completed"),
  job("failed", "failed", { error: "boom" }),
  job("running", "running"),
  job("done", "acted_on", { acted_on_action: "applied" }),
];

function client(f: Finding[] = findings, j: Job[] = jobs, checks: CheckSummary[] = summaries) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["checks"], checks);
  qc.setQueryData(["findings"], f);
  qc.setQueryData(["jobs"], j);
  qc.setQueryData(["agent", "approvals", "pending"], []);
  qc.setQueryData(["research", "work"], []);
  qc.setQueryData(["check-sweep-status"], { status: "idle" });
  qc.setQueryData(["settings"], { cleanup_mode: "assisted" });
  // The jobs stream's counts: "Clear failed" would remove one request.
  qc.setQueryData(["jobs", "queueState"], { running: 1, queued: 0, clearable: 1, clearable_failed: 1 });
  qc.setQueryData(["albums-snapshot"], [
    makeAlbum({ id: "present", title: "Here" }),
    makeAlbum({ id: "gone", title: "Gone", missing_since: "2026-01-02T00:00:00Z" }),
  ]);
  seedSnapshot(qc);
  return qc;
}

/** The navigation's snapshot, folded from the lists the test seeded. */
function seedSnapshot(qc: QueryClient, incomplete: string[] = []) {
  qc.setQueryData(
    ["review"],
    snapshotOf({
      findings: qc.getQueryData(["findings"]),
      jobs: qc.getQueryData(["jobs"]),
      work: qc.getQueryData(["research", "work"]),
      approvals: qc.getQueryData(["agent", "approvals", "pending"]),
      albums: qc.getQueryData(["albums-snapshot"]),
      incomplete,
    }),
  );
}

/** What App mounts for the Activity panel: the panel and its `?activity=` links. */
function ActivityHost() {
  useActivityLinks();
  return <ActivityPanel />;
}

function Where() {
  const l = useLocation();
  return <div data-testid="where">{l.pathname + l.search}</div>;
}

function BackButton() {
  const navigate = useNavigate();
  return <button onClick={() => navigate(-1)}>Back</button>;
}

function renderAt(url: string, qc = client()) {
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[url]}>
        <Sidebar />
        <Where />
        <ActivityHost />
        <Routes>
          <Route path="/review" element={<ReviewPage />} />
          <Route path="/attention" element={<AttentionRedirect />} />
          <Route path="/health" element={<HealthRedirect />} />
          <Route path="/health/:checkId" element={<HealthRedirect />} />
          <Route path="/jobs" element={<JobsRedirect />} />
          <Route path="/jobs/:jobId" element={<JobsRedirect />} />
          <Route path="/start" element={<Link to="/review">go</Link>} />
          <Route path="/library/:albumId" element={<BackButton />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return qc;
}

const where = () => screen.getByTestId("where").textContent;
const rail = () => screen.getByRole("navigation", { name: "Filters" });
const pick = (label: string) => fireEvent.click(within(rail()).getByText(label));
const railRows = () => [...rail().querySelectorAll("button")].map((b) => b.textContent);
const current = () => [...rail().querySelectorAll('[aria-current="true"]')].map((b) => b.textContent);
const summary = () => document.querySelector("[data-review-summary]")!.textContent;
const navLink = () => screen.getByRole("link", { name: /Review/ });
/** The badge as shown, without its screen-reader words. */
const badge = () => {
  const b = navLink().querySelector("[data-badge]");
  return b ? b.firstChild!.textContent : null;
};
const rows = () => [...document.querySelectorAll("[data-review-row]")] as HTMLElement[];
const rowKeys = () => rows().map((r) => r.dataset.reviewRow);
const rowOf = (id: string) => document.querySelector(`[data-review-row="${id}"]`) as HTMLElement;
const itemKeys = () =>
  [...document.querySelectorAll("[data-review-item]")].map((e) => (e as HTMLElement).dataset.reviewItem);
const expand = (id: string) => fireEvent.click(rowOf(id).querySelector("button[aria-expanded]")!);
const scrollerEl = () => document.querySelector('div[tabindex="-1"]') as HTMLElement;

afterEach(() => {
  vi.unstubAllGlobals();
  vi.clearAllMocks();
  sessionStorage.clear();
  resetActivityPanel();
});

describe("batched proposals awaiting review", () => {
  const workItem = (albumId: string, over: Partial<DelegatedWorkItem> = {}): DelegatedWorkItem => ({
    workId: `w-${albumId}`,
    albumId,
    albumLabel: null,
    kind: "metadata.identify",
    state: "awaiting_review",
    revision: 1,
    holder: null,
    lastHeartbeatAt: null,
    leaseExpiresAt: null,
    attempts: 0,
    maxAttempts: 3,
    lastError: null,
    waitingForAgent: false,
    claimedAt: null, outcome: null, endReason: null, batchOrigin: null,
    batchId: "b1",
    ...over,
  });

  it("one unbatched and two batched proposals are three album rows, and the badge says 3", () => {
    const qc = client([], [job("proposed", "completed")]);
    qc.setQueryData(["albums-snapshot"], [
      makeAlbum({ id: "present", title: "Here" }),
      makeAlbum({ id: "b-one", title: "Batched one" }),
      makeAlbum({ id: "b-two", title: "Batched two" }),
    ]);
    qc.setQueryData(["research", "work"], [
      workItem("b-one"),
      // Two requests of one album are one job, as on a card.
      workItem("b-two"),
      workItem("b-two", { workId: "w-b-two-cover", kind: "cover.research" }),
      // Neither waits for the user.
      workItem("present", { workId: "w-queued", state: "queued" }),
      workItem("b-one", { workId: "w-solo", batchId: null, state: "queued" }),
    ]);
    seedSnapshot(qc);
    renderAt("/review", qc);
    const filter = screen.getByRole("link", { name: /Jobs to review/ });
    expect(filter.textContent).toContain("3");
    expect(filter.getAttribute("title")).toBe("3 albums · 3 jobs awaiting review");
    expect(badge()).toBe("3");
    expect(summary()).toBe("3 albums need you");
    expect(rowKeys()).toEqual(["present", "b-one", "b-two"].sort((a, b) => {
      const title = { present: "Here", "b-one": "Batched one", "b-two": "Batched two" } as Record<string, string>;
      return title[a]!.localeCompare(title[b]!);
    }));
  });
});

describe("the acceptance example", () => {
  const twoWarnOneInfo = [
    finding(1),
    finding(2),
    finding(3, { severity: "info", summary: "just so you know" }),
  ];

  it("two warnings and one informational finding of one album: Review 1, one row, three items", () => {
    renderAt("/review", client(twoWarnOneInfo, []));
    expect(badge()).toBe("1");
    expect(navLink().textContent).toBe("Review1 album");
    expect(summary()).toBe("1 album needs you");
    expect(within(rail()).getAllByText("Track gaps")).toHaveLength(1);
    expect(current()).toEqual(["All open1 album"]);
    expect(rowKeys()).toEqual(["present"]);
    // Informational on the first visit, one activation away.
    expand("present");
    expect(itemKeys()).toEqual(["finding:1", "finding:2", "finding:3"]);
    expect([...document.querySelectorAll("[data-urgency]")].map((e) => e.textContent)).toEqual([
      "Warning",
      "Warning",
      "Suggestion",
    ]);
  });

  it("with only the informational finding left, Review 1 opens to it; ignoring it clears the badge", async () => {
    const info = finding(3, { severity: "info", summary: "just so you know" });
    const fetchMock = vi.fn(async () =>
      new Response(JSON.stringify({ ...info, ignored_at: "2026-01-03T00:00:00Z" }), {
        status: 200,
        headers: { "content-type": "application/json" },
      }),
    );
    vi.stubGlobal("fetch", fetchMock);
    const qc = renderAt("/review", client([info], []));
    expect(badge()).toBe("1");
    expect(summary()).toBe("1 album needs you");
    expand("present");
    expect(itemKeys()).toEqual(["finding:3"]);

    fireEvent.pointerDown(screen.getByRole("button", { name: "Ignore" }), { button: 0, pointerType: "mouse" });
    fireEvent.click(await screen.findByRole("button", { name: "Ignore finding" }));
    await waitFor(() =>
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/checks/track-gaps/findings/3/ignore",
        expect.objectContaining({ method: "POST" }),
      ),
    );
    // The checks stream refreshes the findings and the snapshot.
    act(() => {
      qc.setQueryData(["findings"], []);
      seedSnapshot(qc);
    });
    await waitFor(() => expect(badge()).toBeNull());
    expect(navLink().textContent).toBe("Review");
    expect(screen.getByRole("heading", { name: "All clear." })).toBeTruthy();
  });

  it("a failed request and a ready proposal are items of the album's row; a running job is not", () => {
    renderAt("/review", client(twoWarnOneInfo, [job("proposed", "completed"), job("failed", "failed"), job("running", "running")]));
    expect(badge()).toBe("1");
    expect(rowKeys()).toEqual(["present"]);
    expand("present");
    expect(itemKeys()).toEqual(["job:failed", "job:proposed", "finding:1", "finding:2", "finding:3"]);
    expect(screen.queryByText("Album running")).toBeNull();
    // The row's title opens the album.
    fireEvent.click(within(rows()[0]!).getByRole("link", { name: "Here — Artist present" }));
    expect(where()).toContain("/library/present");
  });

  it("a part that could not be read makes the heading and the badge lower bounds, and says which", () => {
    const qc = client(twoWarnOneInfo, []);
    seedSnapshot(qc, ["requests"]);
    renderAt("/review", qc);
    expect(badge()).toBe("1+");
    expect(summary()).toBe("At least 1 album need you");
    expect(rowKeys()).toEqual(["present"]);
  });
});

describe("All open", () => {
  it("lists every album with something open, most pressing first, with the rail of filters", () => {
    renderAt("/review");
    // A failed request outranks an error finding.
    expect(rowKeys()).toEqual(["present", "gone"]);
    expect(railRows()).toEqual([
      "All open2 albums",
      "Suggestions1 album",
      "Failed research1 album",
      "Track gaps3 findings",
      "No cover art1 finding",
      "Ignored findings",
      "Research requests and history",
    ]);
    expect(current()).toEqual(["All open2 albums"]);
    expect(summary()).toBe("2 albums need you");
    expect(badge()).toBe("2");
    // Ignored, running and finished are not listed.
    expand("present");
    expect(screen.queryByText("ignored one")).toBeNull();
    expect(screen.queryByText("Album running")).toBeNull();
    expect(screen.queryByText("Album done")).toBeNull();
  });

  it("the badge is neutral, not a warning", () => {
    renderAt("/review");
    const b = navLink().querySelector("[data-badge]")!;
    expect(b.className).not.toContain("text-warn");
    expect(b.className).not.toContain("text-err");
  });
});

describe("filters", () => {
  it("a check filter shows N of M items and leaves the badge alone; exactly one filter is current", () => {
    renderAt("/review");
    pick("Track gaps");
    expect(where()).toBe("/review?check=track-gaps");
    expect(summary()).toBe("2 of 2 albums · Track gaps");
    expect(badge()).toBe("2");
    expect(current()).toEqual(["Track gaps3 findings"]);
    expect(screen.getByRole("heading", { name: "Track gaps" })).toBeTruthy();
    expect(screen.getByText("Track gaps description")).toBeTruthy();
    expect(rowKeys()).toEqual(["present", "gone"]);
    // The check's findings come first in the row it matched.
    expand("present");
    expect(itemKeys().slice(0, 2)).toEqual(["finding:1", "finding:3"]);
  });

  it("type filters list suggestions or failed research", () => {
    renderAt("/review");
    pick("Failed research");
    expect(where()).toBe("/review?kind=failed");
    expect(rowKeys()).toEqual(["present"]);
    expect(screen.getByRole("button", { name: "Clear 1 failed" })).toBeTruthy();
    pick("Suggestions");
    expect(where()).toBe("/review?kind=proposed");
    expect(rowKeys()).toEqual(["present"]);
    expect(summary()).toBe("1 of 2 albums · Suggestions");
  });

  it("Clear failed shows the server's count, which also covers batched requests and history-only records", async () => {
    const fetchMock = vi.fn(async () =>
      new Response(JSON.stringify({ deleted_count: 4, statuses: ["failed"] }), {
        status: 200,
        headers: { "content-type": "application/json" },
      }),
    );
    vi.stubGlobal("fetch", fetchMock);
    const qc = client();
    // One failed card is listed; the delete also removes a failed and a
    // cancelled batched request and a failed history-only record.
    qc.setQueryData(["jobs", "queueState"], { running: 1, queued: 0, clearable: 1, clearable_failed: 4 });
    renderAt("/review?kind=failed", qc);
    expect(rowKeys()).toEqual(["present"]);
    const clear = screen.getByRole("button", { name: "Clear 4 failed" });
    clear.focus();
    fireEvent.click(clear);
    expect(await screen.findByRole("heading", { name: "Remove 4 failed records?" })).toBeTruthy();
    // The number is the server's, so the records need not all be listed, and
    // that is part of what is read when the dialog opens.
    const dialog = screen.getByRole("dialog");
    const description = document.getElementById(dialog.getAttribute("aria-describedby") ?? "");
    expect(description?.textContent).toContain("can include records not listed here");
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(fetchMock).not.toHaveBeenCalled();
    await waitFor(() => expect(document.activeElement).toBe(clear));
    fireEvent.click(clear);
    fireEvent.click(screen.getByRole("button", { name: "Remove 4" }));
    await waitFor(() =>
      expect(fetchMock).toHaveBeenCalledWith("/api/ai/jobs?status=failed", expect.objectContaining({ method: "DELETE" })),
    );
    // The stream's next frame: nothing left to clear, no button.
    act(() => qc.setQueryData(["jobs", "queueState"], { running: 1, queued: 0, clearable: 1, clearable_failed: 0 }));
    await waitFor(() => expect(screen.queryByRole("button", { name: /^Clear \d+ failed$/ })).toBeNull());
  });

  it("an album filter narrows any type, shows as a chip, and clears", () => {
    renderAt("/review?album=gone");
    expect(rowKeys()).toEqual(["gone"]);
    expect(summary()).toBe("1 of 2 albums · Gone — Artist");
    expect(screen.getByText("Album: Gone — Artist")).toBeTruthy();
    pick("Track gaps");
    expect(where()).toBe("/review?check=track-gaps&album=gone");
    expect(rowKeys()).toEqual(["gone"]);
    fireEvent.click(screen.getByRole("button", { name: "Clear the album filter" }));
    expect(where()).toBe("/review?check=track-gaps");
    expect(rowKeys()).toHaveLength(2);
  });

  it("a check with nothing open, opened by link, says so", () => {
    renderAt("/review?check=track-gaps", client([], []));
    expect(screen.getByRole("heading", { name: "No album matches this filter." })).toBeTruthy();
    expect(current()).toEqual(["Track gaps0 findings"]);
  });

  it("has no Check now and no run controls", () => {
    renderAt("/review?check=track-gaps");
    expect(screen.queryByRole("button", { name: /Check now|Run now|Checking/ })).toBeNull();
  });

  it("disables the fix on a Missing album's finding and says why", () => {
    renderAt("/review?check=track-gaps");
    expand("gone");
    const fixes = screen.getAllByRole("button", { name: /Renumber tracks|Fix track numbers/ }) as HTMLButtonElement[];
    const gone = fixes.find((b) => b.disabled)!;
    expect(gone.title).toMatch(/folder is missing/);
  });
});

describe("a check-wide bulk command", () => {
  const coverChecks: CheckSummary[] = [
    summaries[0],
    { meta: meta("no-cover-art", "No cover art", "Find covers"), open_count: 4, last_run: null },
  ];
  const covers = [
    finding(11, { check_id: "no-cover-art", summary: "c1" }),
    finding(12, { check_id: "no-cover-art", summary: "c2", album_id: "gone" }),
    finding(13, { check_id: "no-cover-art", summary: "c3", album_id: "elsewhere" }),
    finding(14, { check_id: "no-cover-art", summary: "c4", album_id: "elsewhere2" }),
  ];

  // Changed by feature 008: the scope used to be a sentence under the
  // heading, shown beside a narrowed list too. A whole check's button now
  // carries the number itself, and nothing about bulk fixes is left to say.
  it("states the whole library's count on the button", () => {
    renderAt("/review?check=no-cover-art", client(covers, [], coverChecks));
    expect(screen.getByRole("button", { name: "Find covers (4)" })).toBeTruthy();
    expect(document.querySelector("[data-bulk-scope]")).toBeNull();
  });

  // Changed by feature 008: this view used to offer the library-wide action
  // with a note that it reached past the rows shown.
  it("offers no bulk action under an album filter", () => {
    renderAt("/review?check=no-cover-art&album=gone", client(covers, [], coverChecks));
    expect(rowKeys()).toEqual(["gone"]);
    expect(screen.queryByRole("button", { name: /Find covers/ })).toBeNull();
    expect(document.querySelector("[data-bulk-scope]")).toBeNull();
    // The finding's own action is still there (disabled here: Missing album).
    expand("gone");
    expect(within(rows()[0]!).getByRole("button", { name: /Fix|cover/ })).toBeTruthy();
  });

  it("is offered only on a check's filter", () => {
    renderAt("/review", client(covers, [], coverChecks));
    expect(screen.queryByRole("button", { name: /Find covers/ })).toBeNull();
  });
});

describe("jobs in progress and job history are in the Activity panel", () => {
  it("the rail opens Activity over Review; the jobs stay uncounted", async () => {
    renderAt("/review");
    expect(badge()).toBe("2");
    pick("Research requests and history");
    const panel = await screen.findByRole("dialog", { name: "Activity" });
    expect(where()).toBe("/review");
    expect(within(panel).getByText("Album running")).toBeTruthy();
    expect(within(panel).getByText("Album done")).toBeTruthy();
    expect(summary()).toBe("2 albums need you");
  });
});

describe("old links", () => {
  for (const [from, to] of [
    ["/attention", "/review"],
    ["/attention?check=track-gaps", "/review?check=track-gaps"],
    ["/attention?view=suggestions", "/review"],
    ["/attention?view=other", "/review"],
    ["/attention?jobs=proposed", "/review?kind=proposed"],
    ["/attention?jobs=failed", "/review?kind=failed"],
    ["/attention?list=ignored", "/review?show=ignored"],
    ["/attention?job=failed", "/review?job=failed"],
    ["/attention?check=track-gaps&ignored=1", "/review?check=track-gaps&ignored=1"],
    ["/health", "/review"],
    ["/health/track-gaps", "/review?check=track-gaps"],
    ["/jobs/failed", "/review?job=failed"],
  ]) {
    it(`${from} lands on ${to}`, async () => {
      renderAt(from);
      await waitFor(() => expect(where()).toBe(to));
    });
  }

  // Jobs in progress and job history moved to the Activity panel: their
  // old addresses open it over Review, at the section (and job) they named.
  for (const [from, section, job] of [
    ["/attention?jobs=running", "jobs", null],
    ["/attention?jobs=finished", "history", null],
    ["/review?show=running", "jobs", null],
    ["/review?show=history", "history", null],
    ["/jobs", "jobs", null],
    ["/jobs/done", "history", "done"],
    ["/jobs?job=done", "history", "done"],
    ["/review?job=running", "jobs", "running"],
  ] as const) {
    it(`${from} opens Activity at ${section}${job ? ` with ${job} marked` : ""}`, async () => {
      renderAt(from);
      const panel = await screen.findByRole("dialog", { name: "Activity" });
      await waitFor(() => expect(where()).toBe("/review"));
      // Over All open (the page behind the modal panel is hidden from roles).
      const behind = document.querySelector('nav[aria-label="Filters"] [aria-current="true"]');
      expect(behind?.textContent).toBe("All open2 albums");
      await waitFor(() =>
        expect(document.activeElement).toBe(panel.querySelector(`[data-activity-section="${section}"]`)),
      );
      if (job) {
        expect(panel.querySelector(`[data-activity-job="${job}"]`)!.getAttribute("data-current")).toBe("true");
      }
    });
  }

  it("the translation of Needs attention's query string", () => {
    expect(legacyAttentionSearch("?jobs=finished&job=x")).toBe("activity=history&job=x");
    expect(legacyAttentionSearch("?jobs=running")).toBe("activity=jobs");
    expect(legacyAttentionSearch("?view=suggestions")).toBe("");
    expect(reviewUrl({ check: "track-gaps", album: "a1" })).toBe("/review?check=track-gaps&album=a1");
    expect(reviewUrl({ show: "ignored" })).toBe("/review?show=ignored");
  });

  it("?view=suggestions shows informational findings at once", async () => {
    renderAt("/attention?view=suggestions");
    await waitFor(() => expect(where()).toBe("/review"));
    expand("present");
    expect(screen.getByText("just so you know")).toBeTruthy();
  });

  it("a linked failed job is highlighted in All open", async () => {
    renderAt("/jobs/failed");
    await waitFor(() => expect(where()).toBe("/review?job=failed"));
    expect(current()).toEqual(["All open2 albums"]);
    await waitFor(() =>
      expect(document.querySelector('[data-job-id="failed"]')!.className).toContain("bg-accent-soft"),
    );
  });

});

describe("Back from an album", () => {
  it("returns to the same filter, item and scroll position", async () => {
    renderAt("/review?check=track-gaps");
    scrollerEl().scrollTop = 120;
    fireEvent.scroll(scrollerEl());
    expect(sessionStorage.getItem("mm.review.scroll.check.track-gaps")).toBe("120");
    // Open the second row's album.
    fireEvent.click(within(rows()[0]!).getByRole("link", { name: "Here — Artist present" }));
    expect(where()).toMatch(/^\/library\/present/);
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    await waitFor(() => expect(where()).toBe("/review?check=track-gaps"));
    expect(screen.getByRole("heading", { name: "Track gaps" })).toBeTruthy();
    expect(scrollerEl().scrollTop).toBe(120);
    expect(rows().filter((r) => r.dataset.current === "true").map((r) => r.dataset.reviewRow)).toEqual([
      "present",
    ]);
  });

  it("a fresh visit starts at the top with nothing marked", () => {
    sessionStorage.setItem("mm.review.scroll.all", "300");
    sessionStorage.setItem("mm.review.item.all", "present");
    renderAt("/start");
    fireEvent.click(screen.getByRole("link", { name: "go" }));
    expect(scrollerEl().scrollTop).toBe(0);
    expect(rows().some((r) => r.dataset.current === "true")).toBe(false);
  });
});

describe("ignored findings", () => {
  const ignored = finding(9, {
    ignored_at: "2026-01-02T00:00:00Z",
    summary: "ignored gap",
    severity: "warn",
  });

  function stubIgnored() {
    const fetchMock = vi.fn(async (url: string) => {
      if (String(url).startsWith("/api/checks/findings?include_ignored=true")) {
        return new Response(JSON.stringify({ findings: [...findings, ignored] }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      return new Response(JSON.stringify({}), { status: 200, headers: { "content-type": "application/json" } });
    });
    vi.stubGlobal("fetch", fetchMock);
    return fetchMock;
  }

  it("are not counted or listed; a check's filter can show its own, and restore them", async () => {
    const fetchMock = stubIgnored();
    renderAt("/review?check=track-gaps");
    expect(screen.queryByText("ignored gap")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show ignored" }));
    expect(where()).toBe("/review?check=track-gaps&ignored=1");
    expect(await screen.findByText("ignored gap")).toBeTruthy();
    expect(badge()).toBe("2");
    expect(summary()).toBe("2 of 2 albums · Track gaps");

    const row = screen.getByText("ignored gap").closest("div.px-3")!;
    fireEvent.click(within(row as HTMLElement).getByRole("button", { name: "Restore" }));
    await waitFor(() =>
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/checks/track-gaps/findings/9/unignore",
        expect.objectContaining({ method: "POST" }),
      ),
    );
    fireEvent.click(screen.getByRole("button", { name: "Hide ignored" }));
    expect(screen.queryByText("ignored gap")).toBeNull();
  });

  it("have a view of their own, grouped by check", async () => {
    stubIgnored();
    renderAt("/review");
    pick("Ignored findings");
    expect(where()).toBe("/review?show=ignored");
    expect(await screen.findByText("ignored gap")).toBeTruthy();
    expect(screen.getByText("ignored one")).toBeTruthy();
    expect(screen.queryByText("gap 1")).toBeNull();
  });
});

describe("long lists", () => {
  const many = Array.from({ length: 60 }, (_, i) =>
    finding(100 + i, { summary: `many ${i}`, album_id: `m${String(i).padStart(2, "0")}` }),
  );

  it("draws only a window of rows, whose place and number are announced; counts stay true", () => {
    renderAt("/review?all=1", client(many, []));
    // Without a measured layout the first batch is drawn (reviewLarge.test.tsx has the layout).
    expect(rows().length).toBeLessThan(60);
    expect(rows()[0]!.getAttribute("aria-posinset")).toBe("1");
    expect(rows()[0]!.getAttribute("aria-setsize")).toBe("60");
    expect(summary()).toBe("60 albums need you");
    expect(badge()).toBe("60");
    expect(screen.queryByRole("button", { name: /Show all/ })).toBeNull();
  });
});

/** Every request the page made, as "METHOD url". Writes answer yes, reads
 *  answer 404, so no control can be kept from doing what it would do. */
function recordRequests(): string[] {
  const sent: string[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      sent.push(`${method} ${String(url)}`);
      let [status, body]: [number, unknown] =
        method === "GET" ? [404, { detail: "no" }] : [200, { ok: true, message: "ok" }];
      // A batch preview draws what it is answered.
      if (method === "POST" && url === "/api/review/batches") [status, body] = [201, acceptance()];
      if (url.startsWith("/api/review/batches/") && method === "PATCH") body = { totals: totals(4, 5, 16, 2) };
      return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
    }),
  );
  return sent;
}

/** The requests that act on a whole check, or on every failed request. */
const libraryWide = (sent: string[]) =>
  sent.filter((s) => s.includes("/quick-fix-all") || s === "DELETE /api/ai/jobs?status=failed");

const ENABLED = 'button:not([disabled]), a[href], input:not([disabled]), textarea, [role="button"]';
const controls = (root: ParentNode = document) => [...root.querySelectorAll<HTMLElement>(ENABLED)];

function activate(el: HTMLElement, how: "pointer" | "keyboard") {
  if (how === "keyboard") {
    el.focus();
    fireEvent.keyDown(el, { key: "Enter" });
    fireEvent.keyUp(el, { key: "Enter" });
    // What a browser then does for a button or link with focus.
  }
  fireEvent.click(el);
}

/** Use every enabled control of a view, one per fresh page, and everything a
 *  dialog it opens then offers. Returns the requests sent. */
async function useEveryControl(url: string, make: () => QueryClient): Promise<string[]> {
  const sent = recordRequests();
  renderAt(url, make());
  const count = controls().length;
  cleanup();
  for (let i = 0; i < count; i++) {
    for (const how of ["pointer", "keyboard"] as const) {
      sessionStorage.clear();
      resetActivityPanel();
      resetBulkRuns();
      renderAt(url, make());
      const el = controls()[i];
      if (el) activate(el, how);
      for (let n = 0; n < 8; n++) {
        const dialog = document.querySelector('[role="dialog"]');
        // Not the ways out: each would end the dialog before the rest.
        const inner = dialog
          ? controls(dialog).filter((b) => !/^(Cancel|Close|Keep it)?$/.test(b.textContent ?? ""))[n]
          : undefined;
        if (inner) activate(inner, how);
      }
      await act(async () => {});
      cleanup();
    }
  }
  return sent;
}

describe("a narrowed view never acts on the whole check", () => {
  const checks: CheckSummary[] = [
    { meta: { ...meta("track-gaps", "Track gaps", "Renumber all"), fix_kind: "ai-job" }, open_count: 3, last_run: null },
    { meta: { ...meta("no-cover-art", "No cover art", "Find covers"), fix_kind: "ai-job" }, open_count: 3, last_run: null },
  ];
  const three = [
    finding(11, { check_id: "no-cover-art", summary: "c1" }),
    finding(12, { check_id: "no-cover-art", summary: "c2", album_id: "gone" }),
    finding(13, { check_id: "no-cover-art", summary: "c3", album_id: "other" }),
  ];
  const make = (f: Finding[] = three) => () => {
    const qc = client(f, jobs, checks);
    qc.setQueryData(["albums-snapshot"], [
      makeAlbum({ id: "present", title: "Here" }),
      makeAlbum({ id: "gone", title: "Gone", missing_since: "2026-01-02T00:00:00Z" }),
      makeAlbum({ id: "other", title: "Other" }),
    ]);
    return qc;
  };

  it("the crawl reaches a whole check's bulk action", async () => {
    const sent = await useEveryControl("/review?check=no-cover-art", make());
    expect(libraryWide(sent).length).toBeGreaterThan(0);
  }, 30_000);

  it.each<[string, string, Finding[]?]>([
    ["a check and an album", "/review?check=no-cover-art&album=present"],
    ["a check, an album and a finding", "/review?check=no-cover-art&album=present&finding=11"],
    ["a check and a finding", "/review?check=no-cover-art&finding=11"],
    ["an album", "/review?album=present"],
    ["a request", "/review?job=failed"],
    ["failed research of an album", "/review?kind=failed&album=present"],
    ["an empty narrowed list", "/review?check=no-cover-art&album=present", []],
    ["a removed album", "/review?check=no-cover-art&album=removed"],
    ["an unknown check", "/review?check=nope"],
    ["a closed finding", "/review?check=no-cover-art&finding=999"],
    ["an unknown request", "/review?kind=failed&job=expired"],
  ])("sends no library-wide request from %s", async (_name, url, f) => {
    const sent = await useEveryControl(url, make(f));
    expect(libraryWide(sent)).toEqual([]);
  }, 30_000);

  it("keeps each finding's own action, disabled with its reason on a Missing album", () => {
    renderAt("/review?check=no-cover-art&album=present", make()());
    expand("present");
    const own = within(rows()[0]!).getByRole("button", { name: /Find cover art/ }) as HTMLButtonElement;
    expect(own.disabled).toBe(false);
    cleanup();
    renderAt("/review?check=no-cover-art&album=gone", make()());
    expand("gone");
    const gone = within(rows()[0]!).getByRole("button", { name: /Find cover art/ }) as HTMLButtonElement;
    expect(gone.disabled).toBe(true);
    expect(gone.title).toMatch(/folder is missing/);
  });

  it("an album filter lists only that album, and clearing it brings the bulk action back", () => {
    renderAt("/review?check=no-cover-art&album=present", make()());
    expect(rowKeys()).toEqual(["present"]);
    expect(screen.queryByRole("button", { name: /Find covers/ })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Clear the album filter" }));
    expect(screen.getByRole("button", { name: /Find covers \(3\)/ })).toBeTruthy();
  });
});

describe("what a whole check's action covers", () => {
  const checks = (open: number | undefined, id = "no-cover-art"): CheckSummary[] => [
    {
      meta: { ...meta(id, "No cover art", "Find covers"), fix_kind: "ai-job" },
      open_count: open as number,
      last_run: null,
    },
  ];
  const sixty = Array.from({ length: 60 }, (_, i) =>
    finding(i + 1, { check_id: "no-cover-art", album_id: `c${String(i).padStart(2, "0")}` }),
  );

  it("says how many are not shown, on the button and in the confirmation", () => {
    recordRequests();
    renderAt("/review?check=no-cover-art", client(sixty, [], checks(60)));
    fireEvent.click(within(rows()[0]!).getByRole("button", { name: /^Skip for now/ }));
    const button = screen.getByRole("button", { name: /Find covers \(60\)/ });
    expect(button.textContent).toContain("includes 1 not shown here");
    fireEvent.click(button);
    const dialog = screen.getByRole("dialog");
    expect(dialog.textContent).toMatch(/60/);
    expect(dialog.textContent).toMatch(/1 (of them )?(is |are )?not shown/);
  });

  it("says nothing about rows that are merely outside the drawn window", () => {
    renderAt("/review?check=no-cover-art&all=1", client(sixty, [], checks(60)));
    expect(screen.getByRole("button", { name: "Find covers (60)" })).toBeTruthy();
  });

  it.each<[string, number | undefined]>([
    ["unknown", undefined],
    ["at the list limit", FINDINGS_LIST_LIMIT],
  ])("shows a notice and no button when the count is %s", (_name, open) => {
    renderAt("/review?check=no-cover-art", client(sixty, [], checks(open)));
    expect(screen.queryByRole("button", { name: /Find covers/ })).toBeNull();
    expect(document.querySelector("[data-bulk-withheld]")!.textContent).toMatch(
      /Find covers isn't offered/,
    );
  });

  it("closes an unconfirmed confirmation when the view changes", () => {
    recordRequests();
    renderAt("/review?check=no-cover-art", client(sixty, [], checks(60)));
    fireEvent.click(screen.getByRole("button", { name: /Find covers/ }));
    expect(screen.getByRole("dialog")).toBeTruthy();
    // The rail is behind the dialog, as when Back or a link changes the view.
    const allOpen = document.querySelector('nav[aria-label="Filters"] button') as HTMLElement;
    fireEvent.click(allOpen);
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.click(within(rail()).getByText("No cover art"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it.each<[string, string, RegExp]>([
    ["filename-mismatch", "plan-preview", /Review filenames/],
    ["inconsistent-artist-sort", "", /Choose artist sort name/],
  ])("a %s dialog opened from a narrowed view advances only within it", async (checkId, preview, label) => {
    const sent = recordRequests();
    const cluster = { members: [{ kind: "album", album_id: "present", album_artist: "The A", sort: "" }] };
    const list = [1, 2, 3].map((n) =>
      finding(n, { check_id: checkId, album_id: n === 3 ? "gone" : "present", detail: cluster }),
    );
    renderAt(
      `/review?check=${checkId}&album=present`,
      client(list, [], [{ meta: meta(checkId, "Cluster"), open_count: 3, last_run: null }]),
    );
    fireEvent.click(within(rows()[0]!).getAllByRole("button", { name: label })[0]!);
    const dialog = screen.getByRole("dialog");
    expect(dialog.textContent).toContain("1 of 2");
    fireEvent.click(within(dialog).getByRole("button", { name: /Skip/ }));
    await waitFor(() => expect(dialog.textContent).toContain("2 of 2"));
    expect(within(dialog).queryByRole("button", { name: /Skip/ })).toBeNull();
    if (preview) expect(sent.filter((s) => s.includes("/findings/3/"))).toEqual([]);
  });
});

describe("a link to something that no longer exists", () => {
  const notice = () => screen.queryByText(/This link points to/);

  it.each<[string, string, RegExp]>([
    ["a removed album", "/review?check=track-gaps&album=removed", /an album that is no longer in your library/],
    ["an unknown check", "/review?check=nope", /a check that is no longer available/],
    ["a closed finding", "/review?check=track-gaps&finding=999", /a finding that is no longer open/],
    ["an unknown request", "/review?job=expired", /a request that is no longer there/],
    ["an unknown request among the failed", "/review?kind=failed&job=expired", /a request that is no longer there/],
  ])("says so for %s and offers one reset", (_name, url, what) => {
    renderAt(url);
    const message = screen.getByText(/This link points to/).closest('[role="status"]')!;
    expect(message.textContent).toMatch(what);
    expect(rowKeys()).toEqual([]);
    expect(screen.queryByRole("button", { name: /Clear \d+ failed|Show ignored/ })).toBeNull();
    expect(screen.queryByText(/All clear|No album matches|may be incomplete/)).toBeNull();
    const reset = screen.getAllByRole("button", { name: "Reset filters" });
    expect(reset).toHaveLength(1);
    fireEvent.click(reset[0]!);
    expect(where()).toBe("/review");
    expect(notice()).toBeNull();
    expect(rowKeys().length).toBeGreaterThan(0);
  });

  it("is not claimed while the lists load", () => {
    vi.stubGlobal("fetch", vi.fn(() => new Promise<Response>(() => {})));
    const qc = client();
    qc.removeQueries({ queryKey: ["review"] });
    qc.removeQueries({ queryKey: ["albums-snapshot"] });
    renderAt("/review?check=track-gaps&album=removed", qc);
    expect(notice()).toBeNull();
    expect(screen.queryByRole("button", { name: "Reset filters" })).toBeNull();
    expect(screen.getAllByText("Loading…").length).toBeGreaterThan(0);
    expect(screen.queryByText(/No album matches|All clear/)).toBeNull();
  });

  it("a link to a request in progress is not stale: it opens Activity", async () => {
    renderAt("/review?job=running");
    await screen.findByRole("dialog", { name: "Activity" });
    expect(notice()).toBeNull();
  });
});

describe("links to a finding", () => {
  const title = (row: HTMLElement) =>
    within(row).getByRole("link", { name: "Here — Artist present" }) as HTMLAnchorElement;
  const findingTitle = (key: string) =>
    document.querySelector<HTMLAnchorElement>(`[data-review-item="${key}"] [data-finding-title]`)!;

  it("a row's title leads to its album with the finding named, in the tab order", () => {
    renderAt("/review?check=track-gaps&album=present", client([finding(1)], []));
    const link = title(rows()[0]!);
    expect(link.getAttribute("href")).toBe("/library/present?from=review&finding=1");
    expect(link.tabIndex).toBe(0);
  });

  it("a finding with no album is a row of its own with a plain title", () => {
    renderAt("/review?check=track-gaps", client([finding(9, { album_id: null })], []));
    expect(rowKeys()).toEqual(["group:9"]);
    expect(within(rows()[0]!).queryByRole("link")).toBeNull();
  });

  it("finding= opens its row, focuses and announces it, also past row 50, and writes nothing", async () => {
    const sent = recordRequests();
    const many = Array.from({ length: 60 }, (_, i) =>
      finding(i + 1, { album_id: `x${String(i).padStart(2, "0")}` }),
    );
    renderAt("/review?check=track-gaps&finding=55", client(many, []));
    await waitFor(() => expect(document.activeElement).toBe(findingTitle("finding:55")));
    const announced = document.querySelector('[data-announcement][aria-live="polite"]')!.textContent;
    expect(announced).toContain("gap 55");
    fireEvent.click(findingTitle("finding:55"));
    expect(where()).toBe("/library/x54?finding=55");
    expect(sent.filter((s) => !s.startsWith("GET"))).toEqual([]);
  });

  it("Back returns focus to the row's title", async () => {
    renderAt("/review?check=track-gaps");
    fireEvent.click(title(rowOf("present")));
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    await waitFor(() => expect(document.activeElement).toBe(title(rowOf("present"))));
  });

  it("does not take focus again when the lists refresh", async () => {
    const qc = renderAt("/review?check=track-gaps&album=present&finding=1");
    const row = () => rowOf("present");
    await waitFor(() => expect(row().contains(document.activeElement)).toBe(true));
    const other = within(rail()).getByText("All open").closest("button")!;
    other.focus();
    act(() => {
      qc.setQueryData(["findings"], [...findings, finding(6)]);
      seedSnapshot(qc);
    });
    await act(async () => {});
    expect(document.activeElement).toBe(other);
  });
});

describe("a link to one request", () => {
  const delegated = { delegated: true } as unknown as Job["result"];
  const announced = () => document.querySelector("[data-announcement]")!.textContent;
  const card = (id: string) => document.querySelector<HTMLElement>(`[data-job-id="${id}"]`)!;

  it.each(["/review?job=failed", "/review?kind=failed&job=failed"])(
    "%s scrolls to, highlights, focuses and announces its row, once",
    async (url) => {
      for (const over of [{ error: "boom" }, { error: "boom", result: delegated }]) {
        const scrolled = vi.fn();
        Element.prototype.scrollIntoView = scrolled;
        const qc = client(findings, [job("failed", "failed", over)]);
        qc.setQueryData(["research", "failed"], []);
        renderAt(url, qc);
        const row = card("failed");
        await waitFor(() => expect(document.activeElement).toBe(row));
        expect(scrolled.mock.contexts).toContain(row);
        expect(row.className).toContain("bg-accent-soft");
        expect(announced()).toContain("Showing the request for Here");
        const other = within(rail()).getByText("All open").closest("button")!;
        other.focus();
        act(() => {
          qc.setQueryData(["jobs"], [job("failed", "failed", over), job("more", "failed")]);
          seedSnapshot(qc);
        });
        await act(async () => {});
        expect(document.activeElement).toBe(other);
        delete (Element.prototype as Partial<Element>).scrollIntoView;
        cleanup();
      }
    },
  );
});

describe("closing what a link named", () => {
  it("a finding fixed or ignored on the page leaves the rest of its album's row", async () => {
    const list = [finding(1), finding(3), finding(6)];
    const qc = renderAt("/review?check=track-gaps&album=present&finding=1", client(list, []));
    await waitFor(() => expect(itemKeys()).toHaveLength(3));
    act(() => {
      qc.setQueryData(["findings"], list.slice(1));
      seedSnapshot(qc);
    });
    await waitFor(() => expect(where()).toBe("/review?check=track-gaps&album=present"));
    expect(screen.queryByText(/This link points to/)).toBeNull();
    expect(itemKeys()).toEqual(["finding:3", "finding:6"]);
  });

  it("a request removed on the page leaves the failed list", async () => {
    const list = [job("failed", "failed", { error: "boom" }), job("other", "failed", { error: "boom", album_id: "gone" })];
    const qc = renderAt("/review?kind=failed&job=failed", client([], list));
    expect(rowKeys()).toHaveLength(2);
    act(() => {
      qc.setQueryData(["jobs"], list.slice(1));
      seedSnapshot(qc);
    });
    await waitFor(() => expect(where()).toBe("/review?kind=failed"));
    expect(screen.queryByText(/This link points to/)).toBeNull();
    expect(rowKeys()).toEqual(["gone"]);
  });
});

describe("a link followed after coming Back", () => {
  /** What a toast's View does while Review is open. */
  function FollowLink() {
    const navigate = useNavigate();
    return <button onClick={() => navigate("/review?job=failed")}>View</button>;
  }

  it("takes focus to the row it names, not to the row left earlier", async () => {
    sessionStorage.setItem("mm.review.item.all", "present");
    render(
      <QueryClientProvider client={client()}>
        <MemoryRouter initialEntries={["/review"]}>
          <FollowLink />
          <ReviewPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    const left = rowOf("present");
    await waitFor(() => expect(left.contains(document.activeElement)).toBe(true));
    fireEvent.click(screen.getByRole("button", { name: "View" }));
    await waitFor(() =>
      expect(document.activeElement).toBe(document.querySelector('[data-job-id="failed"]')),
    );
    expect(document.querySelector("[data-announcement]")!.textContent).toContain("Showing the request for Here");
  });
});

describe("a list the address needs that failed to load", () => {
  it.each([
    ["checks", "/review?check=no-cover-art", ["checks"]],
    ["albums", "/review?check=track-gaps&album=present", ["albums-snapshot"]],
    ["delegated work", "/review?job=unlisted", ["research", "work"]],
  ])("names %s as unavailable and offers no bulk action", async (label, url, key) => {
    const sent = recordRequests();
    const qc = client();
    qc.removeQueries({ queryKey: key });
    renderAt(url, qc);
    await waitFor(() => expect(document.querySelector(`[data-source="${label}"]`)).toBeTruthy());
    // The rows stay, and showing them does not ask for the list over and over.
    await act(() => new Promise((r) => setTimeout(r, 100)));
    expect(rowKeys().length).toBeGreaterThan(0);
    expect(sent.filter((s) => s === `GET /api/${label}`).length).toBeLessThan(5);
    expect(document.querySelector(`[data-source="${label}"]`)!.textContent).toContain(`Couldn't load ${label}`);
    expect(screen.queryByRole("button", { name: /Find covers/ })).toBeNull();
    expect(screen.queryByText(/This link points to/)).toBeNull();
  });
});

describe("clearing the album filter after following a finding link", () => {
  it("drops the named finding too, so the whole check offers its bulk action again", () => {
    renderAt("/review?check=track-gaps&album=present&finding=1");
    fireEvent.click(screen.getByRole("button", { name: "Clear the album filter" }));
    expect(where()).toBe("/review?check=track-gaps");
  });
});

describe("waiting research in Review (spec 017)", () => {
  const item = (over: Partial<DelegatedWorkItem> = {}): DelegatedWorkItem => ({
    workId: "running", albumId: "present", albumLabel: "Here", kind: "metadata.identify", state: "queued",
    revision: 1, holder: null, lastHeartbeatAt: null, leaseExpiresAt: null, attempts: 0, maxAttempts: 3,
    lastError: null, waitingForAgent: true, claimedAt: null, outcome: null, endReason: null,
    batchOrigin: null, groupId: "running", ...over,
  });
  const withWork = (items: DelegatedWorkItem[]) => {
    const qc = client([finding(1)], [job("running", "queued")]);
    qc.setQueryData(["research", "work"], items);
    qc.setQueryData(["agent", "research-readiness"], [{ name: "Claude", eligible: true }]);
    qc.setQueryData(["research", "running"], [
      { id: "running", kind: "metadata.identify", state: items[0]!.state, revision: 1, digest: null, note: null,
        validation: null, historicalResult: null, result: null },
    ]);
    qc.setQueryData(
      ["review"],
      snapshot({ albums: [albumRow("present", [findingItem(1, "track-gaps"), requestItem("running", "queued")], { title: "Here" })] }),
    );
    return qc;
  };
  const note = () => rowOf("present").querySelector("[data-row-note]")!.textContent;
  const set = (qc: QueryClient, items: DelegatedWorkItem[]) =>
    act(() => {
      qc.setQueryData(["research", "work"], items);
      qc.setQueryData(["research", "running"], [
        { id: "running", kind: "metadata.identify", state: items[0]!.state, revision: 2, digest: null, note: null,
          validation: null, historicalResult: null, result: null },
      ]);
    });

  it("says once that it waits for a prompt, and never that it is in progress", async () => {
    const qc = renderAt("/review", withWork([item()]));
    expect(note()).toBe("Waiting for you to ask Claude to start");
    expand("present");
    expect(rowOf("present").textContent).not.toMatch(/in progress/i);
    expect(screen.getAllByRole("button", { name: "Copy instructions" })).toHaveLength(1);

    set(qc, [item({ waitingForAgent: false })]);
    await waitFor(() => expect(screen.queryByRole("button", { name: "Copy instructions" })).toBeNull());
    expect(note()).toBe("Research queued");

    set(qc, [item({ state: "claimed", waitingForAgent: false, holder: "Claude" })]);
    await waitFor(() => expect(rowOf("present").textContent).toContain("Held by Claude"));
  });

  it("offers the instructions for a request that makes no row of its own", () => {
    const qc = client([], []);
    qc.setQueryData(["research", "work"], [item({ albumId: "gone", workId: "w9", groupId: "g9" })]);
    qc.setQueryData(["agent", "research-readiness"], [{ name: "Claude", eligible: true }]);
    seedSnapshot(qc);
    renderAt("/review", qc);
    expect(screen.getByText(/1 research request: Waiting for you to ask Claude to start/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Copy instructions" })).toBeTruthy();
  });
});

describe("following an album's link to its answer (spec 017)", () => {
  const link = reviewUrl({ kind: "proposed", album: "present" });
  const answered = () => {
    const qc = client([finding(1)], [job("proposed", "completed")]);
    qc.setQueryData(["research", "proposed"], []);
    return qc;
  };

  it("lists that album alone, opened, with all open one step away", async () => {
    renderAt(link, answered());
    expect(rowKeys()).toEqual(["present"]);
    await waitFor(() =>
      expect(rowOf("present").querySelector("button[aria-expanded]")!.getAttribute("aria-expanded")).toBe("true"),
    );
    fireEvent.click(screen.getByRole("button", { name: "Clear the album filter" }));
    expect(where()).toBe("/review?kind=proposed");
  });

  it("says when the album has since been renamed or removed", () => {
    renderAt(reviewUrl({ kind: "proposed", album: "renamed-away" }), answered());
    expect(screen.getByText(/an album that is no longer in your library/)).toBeTruthy();
    expect(rows()).toEqual([]);
  });
});
