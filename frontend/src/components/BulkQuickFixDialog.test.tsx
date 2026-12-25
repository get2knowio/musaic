/**
 * Bulk quick-fix dialog: the run ends with a list of every finding it
 * handled, grouped by outcome (problems first), naming each album and giving
 * a plain-language reason for each one that was not fixed.
 */
import { useState } from "react";
import { afterEach, beforeEach, describe, it, expect, vi } from "vitest";
import { act, render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

vi.mock("sonner", () => ({ toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() }) }));

import ActivityPanel from "@/components/ActivityPanel";
import { BulkQuickFixDialog, RESULT_ROW_LIMIT } from "@/components/BulkQuickFixDialog";
import { openActivityPanel, resetActivityPanel } from "@/lib/activityPanel";
import { getBulkRuns, resetBulkRuns, startBulkRun, stopBulkRun } from "@/lib/bulkRuns";
import type { Album, Finding } from "@/lib/types";

const finding = (id: number): Finding => ({
  id,
  check_id: "tags-out-of-sync",
  album_id: `album-${id}`,
  severity: "warn",
  summary: "s",
  detail: null,
  first_seen_at: "2026-01-01T00:00:00Z",
  last_seen_at: "2026-01-01T00:00:00Z",
  resolved_at: null,
  ignored_at: null,
  ignored_reason: null,
});

const album = (id: number): Album =>
  ({
    id: `album-${id}`,
    dir_name: `Dir ${id}`,
    title: `Title ${id}`,
    artist: `Artist ${id}`,
    album_artist: null,
  }) as unknown as Album;

type Step = { id: number; outcome: string; message: string };

function sse(steps: Step[], done: Record<string, unknown>): string {
  const progress = steps
    .map(
      (s) =>
        `event: progress\ndata: ${JSON.stringify({ finding_id: s.id, outcome: s.outcome, message: s.message })}\n\n`,
    )
    .join("");
  return `event: start\ndata: {"total": ${steps.length}}\n\n${progress}event: done\ndata: ${JSON.stringify(done)}\n\n`;
}

function run(steps: Step[], done: Record<string, number>) {
  vi.stubGlobal(
    "fetch",
    vi.fn(
      async () =>
        new Response(sse(steps, done), { status: 200, headers: { "content-type": "text/event-stream" } }),
    ),
  );
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  qc.setQueryData(["findings"], steps.map((s) => finding(s.id)));
  qc.setQueryData(["albums-snapshot"], steps.map((s) => album(s.id)));
  qc.setQueryData(["jobs"], []);
  render(
    <QueryClientProvider client={qc}>
      <BulkQuickFixDialog
        open
        onClose={() => {}}
        checkId="tags-out-of-sync"
        checkLabel="Tags"
        bulkActionLabel="Apply canonical values"
        fixKind="deterministic"
        totalFindings={steps.length}
      />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
}

const counts = (o: Partial<Record<string, number>>) => ({
  total: 0,
  fixed: 0,
  skipped: 0,
  errors: 0,
  not_applicable: 0,
  still_open: 0,
  ...o,
});

beforeEach(() => vi.clearAllMocks());
afterEach(() => vi.unstubAllGlobals());

describe("bulk fix results list", () => {
  it("lists skipped and failed albums by name with a plain reason, problems first", async () => {
    run(
      [
        { id: 1, outcome: "fixed", message: "Wrote 1 album field(s)" },
        { id: 2, outcome: "skipped", message: "No deterministic fixes available (anchor or canonical missing)" },
        { id: 3, outcome: "error", message: "OperationalError: database is locked" },
        { id: 4, outcome: "not-applicable", message: "Not applicable: Album is missing from disk (missing since X)." },
      ],
      counts({ total: 4, fixed: 1, skipped: 1, errors: 1, not_applicable: 1 }),
    );
    const list = await screen.findByTestId("bulk-results");

    const sections = within(list).getAllByRole("region").map((s) => s.getAttribute("aria-label"));
    expect(sections).toEqual(["Failed", "Skipped", "Not applicable", "Fixed"]);

    expect(within(list).getByText("Artist 3 – Title 3")).toBeInTheDocument();
    expect(list.textContent).toMatch(/Something went wrong with this album/);
    expect(within(list).getByText("Artist 2 – Title 2")).toBeInTheDocument();
    expect(list.textContent).toMatch(/MusicBrainz has no confirmed match for this album yet/);
    expect(list.textContent).toMatch(/folder is missing from disk/);

    // No raw server text, no ids, and no pointer to messages that do not exist.
    expect(document.body.textContent).not.toMatch(/OperationalError|database is locked|anchor or canonical/);
    expect(document.body.textContent).not.toMatch(/album-\d|per-finding messages/);
  });

  it("collapses fixed findings until asked", async () => {
    run(
      [{ id: 1, outcome: "fixed", message: "Wrote 1 album field(s)" }],
      counts({ total: 1, fixed: 1 }),
    );
    const list = await screen.findByTestId("bulk-results");
    expect(within(list).queryByText("Artist 1 – Title 1")).toBeNull();
    fireEvent.click(within(list).getByRole("button", { name: /Fixed \(1\)/ }));
    expect(within(list).getByText("Artist 1 – Title 1")).toBeInTheDocument();
  });

  it("falls back to a generic sentence for a reason it does not know", async () => {
    run(
      [{ id: 1, outcome: "skipped", message: "some internal detail: token=abc123" }],
      counts({ total: 1, skipped: 1 }),
    );
    const list = await screen.findByTestId("bulk-results");
    expect(list.textContent).toMatch(/could not be fixed automatically/);
    expect(document.body.textContent).not.toMatch(/abc123/);
  });

  it("caps a long group at 50 rows with Show all N", async () => {
    const n = 230;
    const steps = Array.from({ length: n }, (_, i) => ({
      id: i + 1,
      outcome: "skipped",
      message: "No deterministic fix found (MB title + fingerprint both inconclusive)",
    }));
    run(steps, counts({ total: n, skipped: n }));
    const list = await screen.findByTestId("bulk-results");
    expect(within(list).getAllByRole("listitem")).toHaveLength(RESULT_ROW_LIMIT);
    fireEvent.click(within(list).getByRole("button", { name: `Show all ${n}` }));
    expect(within(list).getAllByRole("listitem")).toHaveLength(n);
  });

  it("says how many fixes left their finding open", async () => {
    run(
      [{ id: 1, outcome: "fixed", message: "Wrote 1 album field(s)" }],
      counts({ total: 1, fixed: 0, still_open: 1 }),
    );
    const list = await screen.findByTestId("bulk-results");
    expect(list.textContent).toMatch(/1 of these did not fully resolve their finding and is still open/);
  });
});

/**
 * A run whose stream the test feeds by hand: `push` sends SSE blocks,
 * `end` closes the response (without `done` unless one was pushed).
 */
function liveRun(total: number) {
  const enc = new TextEncoder();
  let ctrl!: ReadableStreamDefaultController<Uint8Array>;
  const body = new ReadableStream<Uint8Array>({
    start(c) {
      ctrl = c;
    },
  });
  const aborted = vi.fn();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_url: string, init?: RequestInit) => {
      init?.signal?.addEventListener("abort", () => {
        aborted();
        try {
          ctrl.error(Object.assign(new Error("aborted"), { name: "AbortError" }));
        } catch {
          /* already closed */
        }
      });
      return new Response(body, { status: 200, headers: { "content-type": "text/event-stream" } });
    }),
  );
  const ids = Array.from({ length: total }, (_, i) => i + 1);
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  qc.setQueryData(["findings"], ids.map(finding));
  qc.setQueryData(["albums-snapshot"], ids.map(album));
  qc.setQueryData(["jobs"], []);
  qc.setQueryData(["check-sweep-status"], { status: "idle", total: 0, completed: 0, current_check: null, started_at: null, completed_at: null });
  qc.setQueryData(["fingerprint-pool-status"], { status: "idle", library_dir: null, total: 0, completed: 0, errors: 0, current_album_id: null, started_at: null, completed_at: null, skip_reason: null });
  qc.setQueryData(["jobs", "queueState"], { running: 0, queued: 0, clearable: 0 });
  const onClose = vi.fn();
  const view = render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <BulkQuickFixDialog
          open
          onClose={onClose}
          checkId="tags-out-of-sync"
          checkLabel="Tags"
          bulkActionLabel="Apply canonical values"
          fixKind="deterministic"
          totalFindings={total}
        />
        <ActivityPanel />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
  return {
    push: (event: string, data: unknown) =>
      act(async () => {
        ctrl.enqueue(enc.encode(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`));
        await new Promise((r) => setTimeout(r, 0));
      }),
    end: () =>
      act(async () => {
        ctrl.close();
        await new Promise((r) => setTimeout(r, 0));
      }),
    aborted,
    onClose,
    view,
  };
}

describe("stopping or losing a bulk run keeps what it did (#186)", () => {
  beforeEach(() => {
    resetBulkRuns();
    resetActivityPanel();
  });

  it("Stop after one completed item: the partial outcome stays, Close is separate, Activity keeps it", async () => {
    const run = liveRun(3);
    await run.push("start", { total: 3 });
    await run.push("progress", { finding_id: 1, outcome: "fixed", message: "Wrote 1 album field(s)" });
    await screen.findByText("Processing 1 of 3");

    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    expect(run.aborted).toHaveBeenCalled();
    // Still open, with the summary: confirmed vs. not known.
    const partial = await waitFor(() => document.querySelector("[data-bulk-partial]") as HTMLElement);
    expect(partial.textContent).toMatch(/Stopped after 1 of 3/);
    expect(partial.textContent).toMatch(/fixes made stay made/);
    expect(partial.textContent).toMatch(/other 2 have no confirmed outcome/);
    expect(run.onClose).not.toHaveBeenCalled();
    fireEvent.click(within(screen.getByTestId("bulk-results")).getByRole("button", { name: /Fixed \(1\)/ }));
    expect(screen.getByText("Artist 1 – Title 1")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();

    // Dismissed, the summary is still in Activity.
    run.view.unmount();
    render(
      <QueryClientProvider client={new QueryClient()}>
        <MemoryRouter>
          <ActivityPanel />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    act(() => openActivityPanel());
    const panel = await screen.findByRole("dialog", { name: "Activity" });
    const card = panel.querySelector('[data-activity^="bulk-"]') as HTMLElement;
    expect(card.querySelector("[data-activity-state]")!.getAttribute("data-activity-state")).toBe("stopped");
    fireEvent.click(within(card).getByRole("button", { name: "Show results (1)" }));
    fireEvent.click(within(card).getByRole("button", { name: /Fixed \(1\)/ }));
    // The result links to its album.
    expect(within(card).getByRole("link", { name: "Artist 1 – Title 1" })).toHaveAttribute("href", "/library/album-1");
  });

  it("normal completion: completed, every outcome listed", async () => {
    const run = liveRun(2);
    await run.push("start", { total: 2 });
    await run.push("progress", { finding_id: 1, outcome: "fixed", message: "Wrote 1 album field(s)" });
    await run.push("progress", { finding_id: 2, outcome: "skipped", message: "x" });
    await run.push("done", counts({ total: 2, fixed: 1, skipped: 1 }));
    await screen.findByTestId("bulk-results");
    expect(document.body.textContent).toMatch(/Resolved 1 of 2 findings/);
    expect(document.querySelector("[data-bulk-partial]")).toBeNull();
  });

  it("an interrupted stream says what is confirmed and that the rest is not known", async () => {
    const run = liveRun(3);
    await run.push("start", { total: 3 });
    await run.push("progress", { finding_id: 1, outcome: "fixed", message: "Wrote 1 album field(s)" });
    await run.end();
    const partial = await waitFor(() => document.querySelector("[data-bulk-partial]") as HTMLElement);
    expect(partial.textContent).toMatch(/connection to the run was lost after 1 of 3/);
    expect(partial.textContent).toMatch(/other 2 have no confirmed outcome/);
    expect(screen.getByTestId("bulk-results")).toBeInTheDocument();
  });

  it("closing the dialog mid-run does not stop the run", async () => {
    const run = liveRun(2);
    await run.push("start", { total: 2 });
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(run.onClose).toHaveBeenCalled();
    expect(run.aborted).not.toHaveBeenCalled();
  });
});

describe("sending what the resolver can't settle to the assistant", () => {
  const pairing = (revokedAt: string | null) => ({
    id: revokedAt ? "old" : "p1",
    name: "Assistant",
    scopes: ["research"],
    policy: {},
    createdAt: "2026-11-01T00:00:00Z",
    lastUsedAt: null,
    revokedAt,
  });

  function open(opts: {
    pairings: ReturnType<typeof pairing>[];
    /** Whether the added assistants may take research work. */
    eligible?: boolean;
    fixKind?: "ai-job" | "deterministic";
    steps?: Step[];
    done?: Record<string, unknown>;
  }) {
    const urls: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string) => {
        // Only the run's own request is of interest here.
        if (String(url).includes("/quick-fix-all")) urls.push(String(url));
        const body = sse(
          opts.steps ?? [{ id: 1, outcome: "skipped", message: "No match" }],
          opts.done ?? counts({ total: 1, skipped: 1 }),
        );
        return new Response(body, { status: 200, headers: { "content-type": "text/event-stream" } });
      }),
    );
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
    qc.setQueryData(["findings"], [finding(1), finding(2), finding(3)]);
    qc.setQueryData(["albums-snapshot"], [album(1), album(2), album(3)]);
    qc.setQueryData(["jobs"], []);
    // What the rule "may this one take research work" answers for each.
    qc.setQueryData(
      ["agent", "research-readiness"],
      opts.pairings
        .filter((p) => p.revokedAt === null)
        .map((p) => ({ id: p.id, name: p.name, eligible: opts.eligible ?? true })),
    );
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <BulkQuickFixDialog
            open
            onClose={() => {}}
            checkId="unidentified-album"
            checkLabel="Unidentified album"
            bulkActionLabel="Identify on MusicBrainz"
            fixKind={opts.fixKind ?? "ai-job"}
            totalFindings={3}
          />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    return urls;
  }

  const choice = () => screen.queryByRole("checkbox", { name: /Send what the resolver can't settle to my assistant/ });

  beforeEach(() => resetBulkRuns());

  /** A run request's path and query, whatever order the parameters are in. */
  const asked = (url: string) => {
    const u = new URL(url, "http://app.invalid");
    return { path: u.pathname, query: Object.fromEntries(u.searchParams) };
  };
  const PATH = "/api/checks/unidentified-album/quick-fix-all";

  it("is on by default when an assistant has been added, shows the count in scope, and asks for research", async () => {
    const urls = open({ pairings: [pairing(null)] });
    expect(choice()).toBeChecked();
    expect(choice()).toHaveAccessibleDescription("3 findings in scope");
    fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
    await waitFor(() => expect(urls).toHaveLength(1));
    expect(asked(urls[0])).toEqual({ path: PATH, query: { research: "1", confirmed: "3" } });
  });

  it("is off by default with no assistant (or only a revoked one), and the run is resolver-only", async () => {
    const urls = open({ pairings: [pairing("2026-11-02T00:00:00Z")] });
    expect(choice()).not.toBeChecked();
    fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
    await waitFor(() => expect(urls).toHaveLength(1));
    expect(asked(urls[0])).toEqual({ path: PATH, query: { confirmed: "3" } });
  });

  it("is off by default when the assistant added may not take the work, and says so", async () => {
    const urls = open({ pairings: [pairing(null)], eligible: false });
    expect(choice()).not.toBeChecked();
    expect(screen.getByText(/added but may not take this work/)).toHaveTextContent("Assistant is added");
    fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
    await waitFor(() => expect(urls).toHaveLength(1));
    expect(asked(urls[0])).toEqual({ path: PATH, query: { confirmed: "3" } });
  });

  it("can be changed before the run starts", async () => {
    const urls = open({ pairings: [] });
    expect(choice()).not.toBeChecked();
    fireEvent.click(choice()!);
    expect(choice()).toBeChecked();
    fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
    await waitFor(() => expect(urls).toHaveLength(1));
    expect(asked(urls[0])).toEqual({ path: PATH, query: { research: "1", confirmed: "3" } });
  });

  it("has no model gating: offered and worded the same without any provider, naming no AI", async () => {
    // Nothing seeds a provider list; the dialog does not ask for one.
    open({ pairings: [] });
    expect(screen.getByRole("button", { name: "Start applying" })).toBeEnabled();
    const text = document.body.textContent ?? "";
    expect(text).not.toMatch(/\bAI\b|Claude|quota/);
    fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
    await waitFor(() => expect(screen.getByText(/The reasons are listed below|the reasons are listed below/)).toBeInTheDocument());
    expect(document.body.textContent ?? "").not.toMatch(/\bAI\b|Claude|quota|individually/);
  });

  it("is not offered for a check whose Fix never goes to research", async () => {
    const urls = open({ pairings: [pairing(null)], fixKind: "deterministic" });
    expect(choice()).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
    await waitFor(() => expect(urls).toHaveLength(1));
    expect(asked(urls[0])).toEqual({ path: PATH, query: { confirmed: "3" } });
  });

  it("the summary says what was settled, sent for research in one batch, already requested, skipped and failed", async () => {
    open({
      pairings: [pairing(null)],
      steps: [
        { id: 1, outcome: "sent-for-research", message: "Sent for research." },
        { id: 2, outcome: "already-requested", message: "Research is already requested for this album." },
        { id: 3, outcome: "fixed", message: "Saved the match." },
      ],
      done: {
        ...counts({ total: 10, fixed: 4, skipped: 1, errors: 1 }),
        sent_for_research: 3,
        already_requested: 1,
        batch_id: "11111111-2222-4333-8444-555555555555",
      },
    });
    fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
    const line = await waitFor(() => {
      const el = document.querySelector("[data-bulk-research-summary]");
      expect(el).not.toBeNull();
      return el!;
    });
    expect(line.textContent?.replace(/\s+/g, " ").trim()).toBe(
      "Settled 4. Sent 3 for research (one batch). 1 already requested. Skipped 1, failed 1.",
    );
    // Each album is listed under what happened to it, in plain words.
    const list = screen.getByTestId("bulk-results");
    const sections = within(list).getAllByRole("region").map((r) => r.getAttribute("aria-label"));
    expect(sections).toEqual(["Sent for research", "Already requested", "Fixed"]);
    expect(within(list).getByText("Sent to your assistant for research.")).toBeInTheDocument();
    expect(within(list).getByText("Research is already requested for this album.")).toBeInTheDocument();
  });

  it("a resolver-only run keeps its summary as before", async () => {
    open({ pairings: [], done: counts({ total: 1, skipped: 1 }) });
    fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
    await screen.findByTestId("bulk-results");
    expect(document.querySelector("[data-bulk-research-summary]")).toBeNull();
  });
});

describe("a run starts only for the number confirmed", () => {
  beforeEach(() => resetBulkRuns());

  const json = (status: number, body: unknown) =>
    new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

  function open(answers: Array<() => Response>, notShown = 0) {
    const urls: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string) => {
        if (!String(url).includes("/quick-fix-all")) return json(404, { detail: "not found" });
        urls.push(String(url));
        return answers[urls.length - 1]();
      }),
    );
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
    qc.setQueryData(["findings"], [finding(1), finding(2), finding(3)]);
    qc.setQueryData(["albums-snapshot"], [album(1), album(2), album(3)]);
    qc.setQueryData(["jobs"], []);
    qc.setQueryData(["agent", "research-readiness"], []);
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <BulkQuickFixDialog
            open
            onClose={() => {}}
            checkId="tags-out-of-sync"
            checkLabel="Tags"
            bulkActionLabel="Apply canonical values"
            fixKind="deterministic"
            totalFindings={3}
            notShown={notShown}
          />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    return urls;
  }

  const stream = () =>
    new Response(sse([{ id: 1, outcome: "skipped", message: "x" }], counts({ total: 5, skipped: 5 })), {
      status: 200,
      headers: { "content-type": "text/event-stream" },
    });

  it("a list that changed shows the new number, starts nothing, and asks again", async () => {
    const urls = open([() => json(409, { detail: "The open findings changed.", open: 5 }), stream]);
    fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
    const notice = await screen.findByText(/list changed/i);
    expect(notice.textContent).toMatch(/\b5\b/);
    expect(urls).toHaveLength(1);
    // Nothing ran, so Activity has nothing to list.
    expect(getBulkRuns()).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
    await waitFor(() => expect(urls).toHaveLength(2));
    expect(new URL(urls[1], "http://app.invalid").searchParams.get("confirmed")).toBe("5");
    await screen.findByTestId("bulk-results");
  });

  it.each([
    [5, "4 of them are not shown"],
    [2, "1 of them are not shown"],
    [1, null],
  ])("the number not shown follows the new number (%s)", async (now, text) => {
    open([() => json(409, { detail: "The open findings changed.", open: now })], 2);
    fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
    await screen.findByText(/list changed/i);
    const dialog = screen.getByRole("dialog").textContent;
    if (text) expect(dialog).toContain(text);
    else expect(dialog).not.toContain("not shown");
  });

  it("offers no start when nothing is open any more", async () => {
    open([() => json(409, { detail: "The open findings changed.", open: 0 })]);
    fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
    const notice = await screen.findByText(/list changed/i);
    expect(notice.textContent).toContain("nothing left to run on");
    expect(screen.queryByRole("button", { name: "Start applying" })).toBeNull();
  });

  it("a refusal that is not about the number still shows the server's reason", async () => {
    open([() => json(409, { detail: "A restore is in progress." })]);
    fireEvent.click(screen.getByRole("button", { name: "Start applying" }));
    expect(await screen.findByText(/A restore is in progress\./)).toBeInTheDocument();
    expect(screen.queryByText(/list changed/i)).toBeNull();
  });
});

describe("the confirmation says what starting will do", () => {
  let sent: ReturnType<typeof vi.fn>;
  beforeEach(() => {
    sent = vi.fn(() => new Promise<Response>(() => {}));
    vi.stubGlobal("fetch", sent);
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    resetBulkRuns();
  });

  type Props = Partial<React.ComponentProps<typeof BulkQuickFixDialog>>;
  function confirmation(props: Props = {}, { paired = false } = {}) {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
    qc.setQueryData(["findings"], [{ ...finding(1), ...(props.checkId && { check_id: props.checkId }) }]);
    qc.setQueryData(["albums-snapshot"], [album(1)]);
    qc.setQueryData(["jobs"], []);
    qc.setQueryData(["agent", "research-readiness"], paired ? [{ id: "p", name: "P", eligible: true }] : []);
    const onClose = vi.fn();
    function Harness() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <button type="button" onClick={() => setOpen(true)}>
            Open
          </button>
          {open && (
            <BulkQuickFixDialog
              open
              onClose={() => {
                onClose();
                setOpen(false);
              }}
              checkId="tags-out-of-sync"
              checkLabel="Tags don't match"
              bulkActionLabel="Apply canonical values"
              fixKind="ai-job"
              totalFindings={4}
              {...props}
            />
          )}
        </>
      );
    }
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <Harness />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    const opener = screen.getByRole("button", { name: "Open" });
    opener.focus();
    fireEvent.click(opener);
    return { opener, onClose };
  }

  const description = () => {
    const id = screen.getByRole("dialog").getAttribute("aria-describedby") ?? "";
    return document.getElementById(id)?.textContent ?? "";
  };
  const startButton = () => screen.queryByRole("button", { name: "Start applying" });

  it("names the check, the whole library, the number and the file effects", () => {
    confirmation();
    expect(description()).toContain("Tags don't match");
    expect(description()).toContain("every open finding in your library");
    expect(description()).toContain("4 findings");
    expect(description()).toContain("Album, sort and track tags are written");
    expect(description()).not.toContain("not shown");
  });

  it("says how many of them the page did not show", () => {
    confirmation({ notShown: 3 });
    expect(description()).toContain("3 of them are not shown");
  });

  it("states the delegation as the research option stands", () => {
    confirmation({}, { paired: true });
    expect(description()).toContain("sent to your assistant with their names");
    fireEvent.click(screen.getByRole("checkbox"));
    expect(description()).toContain("Nothing is sent to your assistant");
    expect(description()).not.toContain("with their names");
  });

  it("says nothing about an assistant for a check that cannot send to one", () => {
    confirmation({ checkId: "inconsistent-artist-sort", fixKind: "deterministic" });
    expect(description()).toContain("exactly one sort name");
    expect(description()).not.toMatch(/assistant/);
  });

  it("names the album when there is one finding", () => {
    confirmation({ totalFindings: 1 });
    expect(description()).toContain("Artist 1 – Title 1");
  });

  it("does not name one album for an artist-sort finding, which is about several", () => {
    confirmation({ checkId: "inconsistent-artist-sort", fixKind: "deterministic", totalFindings: 1 });
    expect(description()).toContain("1 finding");
    expect(description()).not.toContain("It is on");
  });

  it("cannot start while another run is in progress, and can once that one ends", () => {
    const id = startBulkRun({
      checkId: "no-cover-art",
      checkLabel: "No cover art",
      actionLabel: "Find covers",
      fixKind: "ai-job",
      research: false,
      total: 2,
      albumOf: () => ({ id: null, label: "Unknown album" }),
    });
    confirmation();
    expect(description()).toContain("Another bulk fix is running");
    expect(startButton()).toBeNull();
    act(() => stopBulkRun(id));
    expect(description()).not.toContain("Another bulk fix is running");
    expect(startButton()).toBeEnabled();
  });

  it.each([
    ["Cancel", () => fireEvent.click(screen.getByRole("button", { name: "Cancel" }))],
    ["Escape", () => fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" })],
  ])("%s sends nothing and returns focus", async (_name, leave) => {
    const { opener, onClose } = confirmation();
    leave();
    expect(onClose).toHaveBeenCalled();
    expect(sent).not.toHaveBeenCalled();
    await waitFor(() => expect(document.activeElement).toBe(opener));
  });
});
