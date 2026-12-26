/** A change of state is said once, politely, and moves nothing (spec 017). */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

import WorkAnnouncer from "@/components/WorkAnnouncer";
import { counts, run } from "@/test/automation";
import { coverCounts, coverRun, coverStatus } from "@/test/covers";
import type { AutomationRun } from "@/lib/types";
import { noteOwnCancel, resetOwnCancels } from "@/lib/ownCancels";
import type { DelegatedWorkItem } from "@/lib/api";

const item = (n: number, over: Partial<DelegatedWorkItem> = {}): DelegatedWorkItem => ({
  workId: `w${n}`, albumId: `a${n}`, albumLabel: `Album ${n}`, kind: "metadata.identify", state: "queued",
  revision: 1, holder: null, lastHeartbeatAt: null, leaseExpiresAt: null, attempts: 0, maxAttempts: 3,
  lastError: null, waitingForAgent: true, claimedAt: null, outcome: null, endReason: null, batchOrigin: null,
  batchId: "b", ...over,
});
const claimed = (n: number) => item(n, { state: "claimed", holder: "Claude", waitingForAgent: false });
const answered = (n: number, over: Partial<DelegatedWorkItem> = {}) =>
  item(n, { state: "awaiting_review", outcome: "proposal", waitingForAgent: false, ...over });

function open(first: DelegatedWorkItem[], path = "/library") {
  vi.stubGlobal("fetch", vi.fn(async () => Response.json(first)));
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["research", "work"], first);
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[path]}>
        <button type="button">elsewhere</button>
        <WorkAnnouncer />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  const elsewhere = screen.getByRole("button", { name: "elsewhere" });
  elsewhere.focus();
  const read = async (items: DelegatedWorkItem[]) => {
    await act(async () => void qc.setQueryData(["research", "work"], items));
  };
  return { read, elsewhere, qc };
}

const said = () => screen.getByRole("status", { name: "Research progress" });

beforeEach(resetOwnCancels);
afterEach(() => vi.unstubAllGlobals());

describe("announcing research after a scan (spec 019)", () => {
  const record = (id: string, research: unknown) => ({ id, current: true, research });
  const sent = { state: "done", queued: 2 };
  const owed = { state: "owed", queued: 0 };

  function view(records: unknown[], status: Record<string, unknown>) {
    const v = open([]);
    // The cache tells its readers on a timer: each value is seen before the next.
    const set = async (key: string, data: unknown) => {
      await act(async () => {
        v.qc.setQueryData([key], data);
        await new Promise((done) => setTimeout(done, 5));
      });
    };
    return {
      ...v,
      records: (r: unknown[]) => set("scan-records", { records: r }),
      status: (s: unknown) => set("research-after-scan", s),
      start: async () => {
        // The first reads (which answer the work list here) end first.
        await act(() => new Promise<void>((done) => setTimeout(done, 20)));
        await set("scan-records", { records });
        await set("research-after-scan", status);
      },
    };
  }
  const heard = () => said().textContent;

  it("says a dispatch once, not again on a refetch or a second event, and moves nothing", async () => {
    const v = view([record("s1", owed)], { state: "on" });
    await v.start();
    expect(heard()).toBe("");
    await v.records([record("s1", sent)]);
    await waitFor(() => expect(heard()).toBe("2 research requests sent after the scan, waiting for an assistant."));
    const node = said().firstChild;
    await v.records([record("s1", { ...sent })]);
    await v.records([record("s1", sent)]);
    expect(said().firstChild).toBe(node);
    expect(document.activeElement).toBe(v.elsewhere);
  });

  it("says nothing of what was already so when first read", async () => {
    const v = view([record("s1", sent)], { state: "paused", pausedReason: "restored" });
    await v.start();
    expect(heard()).toBe("");
  });

  it("says a pause once", async () => {
    const v = view([], { state: "on" });
    await v.start();
    await v.status({ state: "paused", pausedReason: "assistants_changed" });
    await waitFor(() => expect(heard()).toBe("Research after scans is paused: the assistants changed."));
    const node = said().firstChild;
    await v.status({ state: "paused", pausedReason: "assistants_changed", consentedAt: "x" });
    expect(said().firstChild).toBe(node);
  });
});

describe("announcing the automation rule's runs (spec 020)", () => {
  async function view(first: AutomationRun[]) {
    const v = open([]);
    const set = async (runs: AutomationRun[]) => {
      await act(async () => {
        v.qc.setQueryData(["automation-runs"], { runs });
        await new Promise((done) => setTimeout(done, 5));
      });
    };
    await act(() => new Promise<void>((done) => setTimeout(done, 20)));
    await set(first);
    return { ...v, set };
  }
  const heard = () => said().textContent;
  const running = run({ state: "running", counts: counts({ pending: 2 }) });
  const done = run({ counts: counts({ confirmed: 1, notUnique: 1 }) });

  it("a finished run is announced once", async () => {
    const v = await view([running]);
    await v.set([done]);
    await waitFor(() => expect(heard()).toBe("The automation rule finished: 1 album confirmed, 1 not confirmed."));
    const node = said().firstChild;
    await v.set([{ ...done }]);
    expect(said().firstChild).toBe(node);
  });

  it("a refetch or a reload announces nothing again", async () => {
    const v = await view([done]);
    await v.set([{ ...done }]);
    expect(heard()).toBe("");
  });

  it("says a pause once, with what was done", async () => {
    const v = await view([running]);
    const paused = run({ state: "running", waiting: "paused", counts: counts({ confirmed: 1, pending: 1 }) });
    await v.set([paused]);
    await waitFor(() => expect(heard()).toBe("The automation rule is paused: 1 album confirmed so far."));
    const node = said().firstChild;
    await v.set([{ ...paused }]);
    expect(said().firstChild).toBe(node);
  });

  it("says a list is ready for approval", async () => {
    const v = await view([]);
    await v.set([run({ id: "n", kind: "run_now", state: "awaiting_approval", counts: counts({ wouldConfirm: 2 }) })]);
    await waitFor(() => expect(heard()).toBe("Run now is ready to approve: 2 albums would be confirmed."));
  });
});

describe("announcing changes of research", () => {
  it("says one change with its album, once, and leaves the focus", async () => {
    const view = open([item(1)]);
    expect(said()).toHaveAttribute("aria-live", "polite");
    expect(said().textContent).toBe("");
    await view.read([claimed(1)]);
    await waitFor(() => expect(said().textContent).toBe("Album 1: claimed by Claude."));
    expect(document.activeElement).toBe(view.elsewhere);
  });

  it("says nothing of a read without a change, or of requests it had not seen", async () => {
    const view = open([item(1)]);
    await view.read([item(1, { revision: 2 }), item(2)]);
    expect(said().textContent).toBe("");
  });

  it("says a batch of changes as one sentence with counts", async () => {
    const view = open([item(1), item(2), item(3)]);
    await view.read([claimed(1), claimed(2), answered(3)]);
    await waitFor(() => expect(said().textContent).toBe("2 requests claimed, 1 ready to review."));
  });

  it("says the waiting that a listener ends, and its return", async () => {
    const view = open([item(1)]);
    await view.read([item(1, { waitingForAgent: false })]);
    await waitFor(() => expect(said().textContent).toBe("Album 1: queued."));
    await view.read([item(1)]);
    await waitFor(() => expect(said().textContent).toBe("Album 1: waiting for a prompt."));
  });

  it("leaves to others what a toast or Review already says", async () => {
    const card = open([item(1, { batchId: null })]);
    await card.read([answered(1, { batchId: null })]);
    expect(said().textContent).toBe("");
  });

  it("leaves a returned suggestion to Review while Review is open", async () => {
    const view = open([item(1)], "/review");
    await view.read([answered(1)]);
    expect(said().textContent).toBe("");
    await view.read([item(1, { state: "failed", waitingForAgent: false })]);
    await waitFor(() => expect(said().textContent).toBe("Album 1: failed."));
  });

  // A live region says only what changes in it.
  it("says the same words again for a second change, as a new line", async () => {
    const view = open([item(1), item(2), item(3), item(4)]);
    await view.read([claimed(1), claimed(2), item(3), item(4)]);
    await waitFor(() => expect(said().textContent).toBe("2 requests claimed."));
    const first = said().firstElementChild;
    await view.read([claimed(1), claimed(2), claimed(3), claimed(4)]);
    await waitFor(() => expect(said().firstElementChild).not.toBe(first));
    expect(said().textContent).toBe("2 requests claimed.");
  });

  it("says that an album changed, also in a batch the collector cancelled", async () => {
    const view = open([claimed(1)]);
    noteOwnCancel("b");
    await view.read([item(1, { state: "cancelled", endReason: "stale_context", waitingForAgent: false })]);
    await waitFor(() => expect(said().textContent).toBe("Album 1: cancelled because the album changed."));
  });

  it("does not say again what the collector's own cancel said", async () => {
    const view = open([item(1)]);
    noteOwnCancel("b");
    await view.read([item(1, { state: "cancelled", endReason: "cancelled", waitingForAgent: false })]);
    expect(said().textContent).toBe("");
  });
});

describe("announcing the cover rule's runs (spec 021)", () => {
  function view(state = "active") {
    const v = open([]);
    const set = async (key: string, data: unknown) => {
      await act(async () => {
        v.qc.setQueryData([key], data);
        await new Promise((done) => setTimeout(done, 5));
      });
    };
    const writing = coverRun({ state: "running", counts: coverCounts({ eligible: 2, written: 1 }) });
    return {
      ...v,
      writing,
      runs: (runs: unknown[]) => set("cover-runs", { runs }),
      status: (s: string) => set("cover-rule", coverStatus({ state: s as never })),
      start: async () => {
        await act(() => new Promise<void>((done) => setTimeout(done, 20)));
        await set("cover-rule", coverStatus({ state: state as never }));
        await set("cover-runs", { runs: [writing] });
      },
    };
  }
  const heard = () => said().textContent;

  it("says a finished run once, with its counts", async () => {
    const v = view();
    await v.start();
    expect(heard()).toBe("");
    const done = coverRun({ state: "done", counts: coverCounts({ written: 2, leftOut: 1 }) });
    await v.runs([done]);
    expect(heard()).toBe("The cover run finished: 2 albums written, 1 left out.");
    const line = said().firstChild;
    await v.runs([{ ...done }]);
    expect(said().firstChild).toBe(line);
    expect(document.activeElement).toBe(v.elsewhere);
  });

  it("says a pause once", async () => {
    const v = view();
    await v.start();
    await v.status("paused");
    expect(heard()).toBe("The cover run is paused: 1 album written so far.");
    const line = said().firstChild;
    await v.runs([{ ...v.writing }]);
    expect(said().firstChild).toBe(line);
  });

  it("says an interrupted run", async () => {
    const v = view();
    await v.start();
    await v.runs([coverRun({ state: "interrupted", counts: coverCounts({ written: 1, leftOut: 2 }) })]);
    expect(heard()).toBe("The cover run was interrupted: 1 album written.");
  });

  it("says nothing on a reload: the first read is only remembered", async () => {
    const v = view("paused");
    await v.start();
    expect(heard()).toBe("");
  });

  it("says a list that waits for approval", async () => {
    const v = view();
    await v.start();
    await v.runs([v.writing, coverRun({ id: "c2", state: "evaluating", counts: coverCounts({ pending: 2 }) })]);
    await v.runs([v.writing, coverRun({ id: "c2", counts: coverCounts({ eligible: 2 }) })]);
    expect(heard()).toBe("A covers list is ready to approve: 2 albums.");
  });
});
