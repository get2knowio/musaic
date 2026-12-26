/** Run now (spec 020, FR-024): a list that changes nothing until it is approved. */
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import AutomationRunNowDialog from "@/components/AutomationRunNowDialog";
import type { RunNowScope } from "@/lib/types";
import { counts, preview, run, runAlbum, runDetail } from "@/test/automation";
import { serveAutomation, type Answer } from "@/test/automationServer";

afterEach(() => vi.unstubAllGlobals());

const listed = (over = {}) =>
  runDetail(
    [
      runAlbum({ outcome: "would_confirm" }),
      runAlbum({ albumId: "a2", title: "Twins", outcome: "not_unique", release: undefined, agreed: undefined }),
    ],
    {
      id: "r9",
      kind: "run_now",
      scanId: undefined,
      scope: "library",
      state: "awaiting_approval",
      counts: counts({ wouldConfirm: 1, notUnique: 1 }),
      digest: "L1",
      ...over,
    },
  );

function setup(scope: RunNowScope, count: number | null, extra: Record<string, Answer> = {}) {
  const runs: { value: unknown[] } = { value: [] };
  const server = serveAutomation({
    "/api/automation/preview": preview({ eligible: 5000 }),
    "/api/automation/runs": () => ({ runs: runs.value }),
    "POST /api/automation/run-now": { runId: "r9" },
    "/api/automation/runs/r9": listed(),
    "POST /api/automation/runs/r9/approve": run({ id: "r9", kind: "run_now", state: "running" }),
    "POST /api/automation/runs/r9/cancel": run({ id: "r9", kind: "run_now", state: "cancelled" }),
    ...extra,
  });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const invalidate = vi.spyOn(qc, "invalidateQueries");
  function Page() {
    const [open, setOpen] = useState(false);
    return (
      <>
        <input aria-label="Search" />
        <button type="button" onClick={() => setOpen(true)}>
          Run now
        </button>
        <AutomationRunNowDialog open={open} scope={scope} count={count} onClose={() => setOpen(false)} />
      </>
    );
  }
  render(
    <QueryClientProvider client={qc}>
      <Page />
    </QueryClientProvider>,
  );
  /** As the event would: the runs are read again. */
  const emit = async (next: unknown[]) => {
    runs.value = next;
    await act(() => qc.refetchQueries({ queryKey: ["automation-runs"] }));
  };
  const open = async () => {
    fireEvent.click(screen.getByRole("button", { name: "Run now" }));
    return screen.findByRole("dialog");
  };
  return { ...server, qc, invalidate, emit, open };
}

const evaluating = (pending: number) =>
  run({ id: "r9", kind: "run_now", scope: "library", state: "evaluating", scanId: undefined, counts: counts({ pending, notUnique: 2 - pending }) });
const awaiting = run({ id: "r9", kind: "run_now", scope: "library", state: "awaiting_approval", scanId: undefined, counts: counts({ wouldConfirm: 1, notUnique: 1 }) });

const start = async (t: ReturnType<typeof setup>) => {
  const dialog = await t.open();
  fireEvent.click(await within(dialog).findByRole("button", { name: "Start looking" }));
  await waitFor(() => expect(t.writes()).toEqual(["POST /api/automation/run-now"]));
  return dialog;
};
const list = async (t: ReturnType<typeof setup>) => {
  const dialog = await start(t);
  await t.emit([awaiting]);
  await within(dialog).findByRole("list", { name: "Albums to confirm" });
  return dialog;
};

describe("Run now", () => {
  it.each([
    [{ scope: "library" } as const, null, /5000 albums/],
    [{ scan: "s1" } as const, 2, /2 albums/],
    [{ albums: ["a", "b", "c"] } as RunNowScope, 3, /3 albums/],
  ])("names the scope %j and how long it takes, and starts only on its button", async (scope, count, words) => {
    const t = setup(scope, count);
    const dialog = await t.open();
    await waitFor(() => expect(dialog).toHaveTextContent(words));
    expect(dialog).toHaveTextContent(/one request a second.*at least/i);
    expect(dialog).toHaveTextContent(/Nothing changes until you approve/i);
    expect(t.writes()).toEqual([]);
    fireEvent.click(within(dialog).getByRole("button", { name: "Start looking" }));
    await waitFor(() => expect(t.writes()).toEqual(["POST /api/automation/run-now"]));
    expect(t.sent.find((s) => s.method === "POST")!.body).toEqual(scope);
  });

  it("shows progress as n of m", async () => {
    const t = setup({ scope: "library" }, null);
    const dialog = await start(t);
    await t.emit([evaluating(1)]);
    await waitFor(() => expect(dialog).toHaveTextContent("Looked at 1 of 2 albums."));
  });

  it("shows how much of the approved list is done, the bar as its value", async () => {
    const t = setup({ scope: "library" }, null);
    const dialog = await list(t);
    await t.emit([{ ...awaiting, state: "running", counts: counts({ confirmed: 1, wouldConfirm: 3 }) }]);
    await waitFor(() => expect(dialog).toHaveTextContent("3 of them still to do."));
    const bar = within(dialog).getByRole("progressbar");
    expect(bar).toHaveAttribute("aria-valuenow", "1");
    expect(bar.firstElementChild).toHaveStyle({ width: "25%" });
  });

  it("says what a stopped confirmation had confirmed", async () => {
    const t = setup({ scope: "library" }, null);
    const dialog = await list(t);
    const counted = counts({ confirmed: 1, wouldConfirm: 3 });
    await t.emit([{ ...awaiting, state: "cancelled", counts: counted }]);
    await waitFor(() => expect(dialog).toHaveTextContent("Confirming was stopped. 1 album confirmed before that."));
    await t.emit([{ ...awaiting, state: "skipped", reason: "lapsed", counts: counted }]);
    await waitFor(() =>
      expect(dialog).toHaveTextContent(
        "Confirming ended early: the rule was no longer activated. 1 album confirmed before that.",
      ),
    );
  });

  it("lists what would and would not be confirmed, with reasons and totals", async () => {
    const t = setup({ scope: "library" }, null);
    const dialog = await list(t);
    expect(within(dialog).getByRole("list", { name: "Albums to confirm" })).toHaveTextContent(/Lantern.*1999/);
    const left = within(dialog).getByRole("list", { name: "Albums left out" });
    expect(left).toHaveTextContent(/Twins.*two or more releases fit equally/i);
    expect(dialog).toHaveTextContent("1 album to confirm, 1 left out.");
  });

  it("cancel changes nothing", async () => {
    const t = setup({ scope: "library" }, null);
    const dialog = await list(t);
    fireEvent.click(within(dialog).getByRole("button", { name: "Discard the list" }));
    await waitFor(() => expect(t.writes().at(-1)).toBe("POST /api/automation/runs/r9/cancel"));
    expect(t.writes().some((w) => w.endsWith("/approve"))).toBe(false);
  });

  it("approves the list shown", async () => {
    const t = setup({ scope: "library" }, null);
    const dialog = await list(t);
    fireEvent.click(within(dialog).getByRole("button", { name: "Confirm the 1 album" }));
    await waitFor(() => expect(t.writes().at(-1)).toBe("POST /api/automation/runs/r9/approve"));
    expect(t.sent.find((s) => s.url.endsWith("/approve"))!.body).toEqual({ digest: "L1" });
    expect(t.invalidate).not.toHaveBeenCalled();
  });

  it("Enter in a text field never approves", async () => {
    const t = setup({ scope: "library" }, null);
    const dialog = await list(t);
    // Nor does it where the focus is when the list arrives.
    expect(within(dialog).getByRole("button", { name: "Confirm the 1 album" })).not.toHaveFocus();
    const field = document.querySelector("input")!;
    fireEvent.keyDown(field, { key: "Enter" });
    expect(within(dialog).queryByRole("textbox")).toBeNull();
    expect(t.writes().some((w) => w.endsWith("/approve"))).toBe(false);
  });

  it("events do not move the open list", async () => {
    let detail = listed();
    const t = setup({ scope: "library" }, null, { "/api/automation/runs/r9": () => detail });
    const dialog = await list(t);
    detail = listed({ albums: [], digest: "L2" });
    await t.emit([{ ...awaiting, counts: counts({ wouldConfirm: 9 }) }]);
    await act(() => t.qc.invalidateQueries({ queryKey: ["automation-runs"] }));
    expect(within(dialog).getByRole("list", { name: "Albums to confirm" })).toHaveTextContent("Lantern");
  });

  it("a refused digest asks to prepare again", async () => {
    let digest = "L1";
    const t = setup({ scope: "library" }, null, {
      "/api/automation/runs/r9": () => listed({ digest }),
      "POST /api/automation/runs/r9/approve": () => {
        digest = "L2";
        return Response.json({ detail: "changed", reason: "list_changed" }, { status: 409 });
      },
    });
    const dialog = await list(t);
    fireEvent.click(within(dialog).getByRole("button", { name: "Confirm the 1 album" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(/list changed.*approve/i);
    await new Promise((done) => setTimeout(done, 30));
    expect(t.writes().filter((w) => w.endsWith("/approve"))).toHaveLength(1);
  });

  it("opens the list already being worked on instead of starting another", async () => {
    const t = setup({ scope: "library" }, null);
    await t.emit([awaiting]);
    const dialog = await t.open();
    await within(dialog).findByRole("list", { name: "Albums to confirm" });
    expect(t.writes()).toEqual([]);
  });

  it("names another list as the one already being worked on, and its own scope otherwise", async () => {
    const mine = setup({ scope: "library" }, null);
    expect(await list(mine)).toHaveTextContent("Scope: the whole library.");
    const other = setup({ scan: "s1" }, 2);
    await other.emit([awaiting]);
    fireEvent.click(screen.getAllByRole("button", { name: "Run now" }).at(-1)!);
    const dialogs = await screen.findAllByRole("dialog");
    await waitFor(() => expect(dialogs.at(-1)).toHaveTextContent("Scope: the list already being worked on"));
  });

  it("says when the list is no longer waiting", async () => {
    const t = setup({ scope: "library" }, null);
    const dialog = await list(t);
    await t.emit([{ ...awaiting, state: "skipped", reason: "lapsed" }]);
    await waitFor(() => expect(dialog).toHaveTextContent(/no longer waiting.*no longer activated/i));
    expect(within(dialog).queryByRole("button", { name: /Confirm the/ })).toBeNull();
  });
});
