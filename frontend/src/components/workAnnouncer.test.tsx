/** A change of state is said once, politely, and moves nothing (spec 017). */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

import WorkAnnouncer from "@/components/WorkAnnouncer";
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
  return { read, elsewhere };
}

const said = () => screen.getByRole("status", { name: "Research progress" });

beforeEach(resetOwnCancels);
afterEach(() => vi.unstubAllGlobals());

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
