/**
 * Unavailable is not empty (#323): the review list and the lists its
 * controls read are loading, answered, unavailable or last-known, and the
 * all-clear shows only when the whole list was read and nothing runs. A
 * failed source keeps the rest usable, says so, and offers Retry; the Sidebar
 * badge carries the same uncertainty. The Library page tells a failed
 * settings load (retry) from an unconfigured library (setup) and an
 * unreachable folder (recovery).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import ReviewPage from "@/pages/Review";
import LibraryPage from "@/pages/Library";
import Sidebar from "@/components/Sidebar";
import { makeAlbum } from "@/test/fixtures";
import { snapshotOf } from "@/test/reviewSnapshot";
import type { AgentApproval } from "@/lib/api";
import type { AppConfig, CheckSummary, Finding } from "@/lib/types";

const summaries: CheckSummary[] = [
  {
    meta: {
      id: "track-gaps",
      label: "Track gaps",
      description: "Track gaps description",
      category: "metadata",
      cost: "cheap",
      runs_during_scan: true,
      fix_kind: "deterministic",
      bulk_action_label: null,
    },
    open_count: 1,
    last_run: null,
  },
];

const gap: Finding = {
  id: 1,
  check_id: "track-gaps",
  album_id: "a1",
  severity: "warn",
  summary: "gap 1",
  detail: null,
  first_seen_at: "2026-01-01T00:00:00Z",
  last_seen_at: "2026-01-01T00:00:00Z",
  resolved_at: null,
  ignored_at: null,
  ignored_reason: null,
};

const pending: AgentApproval = {
  id: "ap1",
  pairingId: "p1",
  pairingName: "Helper",
  action: "fix_apply",
  albumId: "a1",
  albumLabel: "Here",
  kinds: ["tags.write"],
  state: "pending",
  reason: null,
  createdAt: "2026-01-01T00:00:00Z",
  expiresAt: "2999-01-01T00:00:00Z",
  decidedAt: null,
  diff: { tags: [{ scope: "album", field: "title", before: "a", after: "b" }], files: [] },
};

/** What each endpoint answers: a body, or a failing status. */
const answers: Record<string, unknown> = {};
const FAIL = Symbol("fail");
const PENDING = Symbol("pending");

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
}

beforeEach(() => {
  for (const k of Object.keys(answers)) delete answers[k];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      const path = String(url).split("?")[0];
      const a = answers[path];
      if (a === FAIL) return json({ detail: "server error" }, 500);
      if (a === PENDING) return new Promise<Response>(() => {});
      if (a !== undefined) return json(a);
      return json({ detail: "not found" }, 404);
    }),
  );
});
afterEach(() => {
  vi.unstubAllGlobals();
  sessionStorage.clear();
});

function client(seed: { findings?: Finding[]; approvals?: AgentApproval[] | null } = {}) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["checks"], summaries);
  qc.setQueryData(["albums-snapshot"], [makeAlbum({ id: "a1", title: "Here" })]);
  if (seed.findings) qc.setQueryData(["findings"], seed.findings);
  qc.setQueryData(["jobs"], []);
  qc.setQueryData(["check-sweep-status"], { status: "idle" });
  // The assistant requests are answered (none) unless a test says otherwise.
  if (seed.approvals !== null) qc.setQueryData(["agent", "approvals", "pending"], seed.approvals ?? []);
  return qc;
}

function renderReview(qc: QueryClient) {
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/review"]}>
        <Sidebar />
        <Routes>
          <Route path="/review" element={<ReviewPage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const navLink = () => screen.getByRole("link", { name: /Review/ });
describe("review sources", () => {
  const checksOk = () => ({ checks: summaries });
  const empty = () => snapshotOf({});
  const ALL = { name: "All clear." };
  const INCOMPLETE = { name: "This list may be incomplete." };

  it("a failed first read: no all-clear, a Retry, and the badge says it does not know", async () => {
    answers["/api/review"] = FAIL;
    answers["/api/checks"] = checksOk();
    renderReview(client({ findings: [] }));
    expect(await screen.findByRole("heading", INCOMPLETE)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Retry the review list" })).toBeTruthy();
    expect(screen.getByText("Couldn't load the review list. What is shown may be incomplete.")).toBeTruthy();
    expect(screen.queryByRole("heading", ALL)).toBeNull();
    await waitFor(() => expect(navLink().textContent).toContain("?"));
  });

  it("a failed refresh keeps the last list and labels it last known", async () => {
    const qc = client({ findings: [gap] });
    qc.setQueryData(["review"], snapshotOf({ findings: [gap] }));
    renderReview(qc);
    expect(document.querySelectorAll("[data-review-row]")).toHaveLength(1);
    answers["/api/review"] = FAIL;
    await act(async () => {
      await qc.refetchQueries({ queryKey: ["review"], exact: true });
    });
    expect(await screen.findByText(/Showing the review list as last loaded/)).toBeTruthy();
    expect(document.querySelectorAll("[data-review-row]")).toHaveLength(1);
    await waitFor(() =>
      expect(navLink().querySelector("[data-badge]")!.getAttribute("title")).toMatch(/last known/),
    );
  });

  it("a successful retry clears the notice and only then shows the all-clear", async () => {
    answers["/api/review"] = FAIL;
    renderReview(client({ findings: [] }));
    const retry = await screen.findByRole("button", { name: "Retry the review list" });
    expect(screen.queryByRole("heading", ALL)).toBeNull();
    answers["/api/review"] = empty();
    fireEvent.click(retry);
    expect(await screen.findByRole("heading", ALL)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Retry the review list" })).toBeNull();
    expect(navLink().textContent).toBe("Review");
  });

  it("a part the snapshot could not read is named, and nothing is all clear", async () => {
    const qc = client({ findings: [] });
    qc.setQueryData(["review"], snapshotOf({ incomplete: ["approvals"] }));
    renderReview(qc);
    expect(screen.getByText("The assistant requests could not be read, so this list may be incomplete.")).toBeTruthy();
    expect(screen.getByRole("heading", INCOMPLETE)).toBeTruthy();
    expect(screen.queryByRole("heading", ALL)).toBeNull();
    expect(navLink().textContent).toContain("?");
  });

  it("a check that did not finish is named, and nothing is all clear", () => {
    const qc = client({ findings: [] });
    qc.setQueryData(["review"], snapshotOf({ checksFailed: ["track-gaps"] }));
    renderReview(qc);
    expect(screen.getByText(/Not finished on this library: Track gaps\./)).toBeTruthy();
    expect(screen.getByRole("heading", INCOMPLETE)).toBeTruthy();
    expect(screen.queryByRole("heading", ALL)).toBeNull();
  });

  it("assistant requests that fail to load leave the row, with its Retry", async () => {
    answers["/api/agent/approvals"] = FAIL;
    const qc = client({ findings: [], approvals: null });
    qc.setQueryData(["review"], snapshotOf({ approvals: [pending] }));
    renderReview(qc);
    expect(await screen.findByText("Couldn't load assistant requests. What is shown may be incomplete.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Retry assistant requests" })).toBeTruthy();
    expect(screen.queryByRole("heading", ALL)).toBeNull();
  });

  it("a pending assistant request is listed with Approve and Deny, and counted in the badge", async () => {
    const qc = client({ findings: [], approvals: [pending] });
    qc.setQueryData(["review"], snapshotOf({ approvals: [pending] }));
    renderReview(qc);
    expect(await screen.findByText("Helper wants to change tags for Here")).toBeTruthy();
    expect(screen.getByRole("button", { name: /^Approve/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /^Deny/ })).toBeTruthy();
    expect(navLink().querySelector("[data-badge]")!.getAttribute("title")).toBe("1 request");
    expect(screen.queryByRole("heading", ALL)).toBeNull();
  });

  it("genuinely empty answers show the all-clear and no badge", () => {
    const qc = client({ findings: [] });
    qc.setQueryData(["review"], empty());
    renderReview(qc);
    expect(screen.getByRole("heading", ALL)).toBeTruthy();
    expect(screen.queryByRole("status")).toBeNull();
    expect(navLink().textContent).toBe("Review");
  });

  it("while nothing has answered it says loading, not all-clear", () => {
    answers["/api/checks/findings"] = PENDING;
    answers["/api/review"] = PENDING;
    answers["/api/agent/approvals"] = PENDING;
    renderReview(client({ approvals: null }));
    expect(screen.getAllByText("Loading…").length).toBeGreaterThan(0);
    expect(navLink().textContent).toBe("Review");
    expect(screen.queryByRole("heading", ALL)).toBeNull();
  });
});

describe("library configuration", () => {
  function renderLibrary(qc: QueryClient) {
    qc.setQueryData(["jobs"], []);
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter initialEntries={["/library"]}>
          <Routes>
            <Route path="/library" element={<LibraryPage />} />
          </Routes>
        </MemoryRouter>
      </QueryClientProvider>,
    );
  }

  it("a failed settings load offers Retry, not setup; a retry that answers shows what it says", async () => {
    answers["/api/config"] = FAIL;
    renderLibrary(client());
    expect(await screen.findByRole("heading", { name: "Couldn't load the library settings" })).toBeTruthy();
    expect(screen.queryByText("Where's your music?")).toBeNull();
    expect(screen.queryByRole("textbox", { name: "Library directory path" })).toBeNull();
    answers["/api/config"] = { library_dir: null, exists: false } satisfies AppConfig;
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("heading", { name: "Where's your music?" })).toBeTruthy();
  });

  it("an unconfigured library offers setup", () => {
    const qc = client();
    qc.setQueryData(["config"], { library_dir: null, exists: false });
    renderLibrary(qc);
    expect(screen.getByRole("heading", { name: "Where's your music?" })).toBeTruthy();
    expect(screen.getByRole("textbox", { name: "Library directory path" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Check again" })).toBeNull();
  });

  it("an unreachable folder offers recovery: try again, or choose another folder", async () => {
    const qc = client();
    qc.setQueryData(["config"], { library_dir: "/Volumes/Music", exists: false });
    renderLibrary(qc);
    expect(screen.getByRole("heading", { name: "Can't reach your music folder" })).toBeTruthy();
    expect(screen.getByText("/Volumes/Music")).toBeTruthy();
    // Reconnecting leads; choosing another folder is a separate action.
    expect(screen.queryByRole("textbox", { name: "Library directory path" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Change folder…" }));
    expect((screen.getByRole("textbox", { name: "Library directory path" }) as HTMLInputElement).value).toBe(
      "/Volumes/Music",
    );
    answers["/api/config"] = { library_dir: "/Volumes/Music", exists: true } satisfies AppConfig;
    answers["/api/albums"] = { albums: [], count: 0, library_dir: "/Volumes/Music", scanned_at: null };
    fireEvent.click(screen.getByRole("button", { name: "Check again" }));
    await waitFor(() => expect(screen.queryByRole("heading", { name: "Can't reach your music folder" })).toBeNull());
  });
});
