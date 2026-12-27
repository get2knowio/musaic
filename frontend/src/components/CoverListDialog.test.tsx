/** The list of the cover rule and its approval (spec 021, FR-012 to FR-014). */
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import CoverListDialog from "@/components/CoverListDialog";
import { serveAutomation, type Answer } from "@/test/automationServer";
import { LISTED, coverCounts, coverList, coverRun } from "@/test/covers";
import type { CoverScope } from "@/lib/types";

afterEach(() => vi.unstubAllGlobals());

function Page({ runId, scope }: { runId: string | null; scope?: CoverScope }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" onClick={() => setOpen(true)}>
        Show the list
      </button>
      <CoverListDialog open={open} runId={runId} scope={scope} onClose={() => setOpen(false)} />
    </>
  );
}

function setup(extra: Record<string, Answer> = {}, props: { runId: string | null; scope?: CoverScope } = { runId: "c1" }) {
  const server = serveAutomation({
    "/api/cover-rule/runs": { runs: [coverRun()] },
    "/api/cover-rule/runs/c1": coverList(LISTED),
    "POST /api/cover-rule/runs/c1/approve": coverRun({ state: "running" }),
    "POST /api/cover-rule/runs/c1/cancel": coverRun({ state: "cancelled" }),
    ...extra,
  });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const invalidate = vi.spyOn(qc, "invalidateQueries");
  render(
    <QueryClientProvider client={qc}>
      <Page {...props} />
    </QueryClientProvider>,
  );
  const opener = screen.getByRole("button", { name: "Show the list" });
  const open = async () => {
    opener.focus();
    fireEvent.click(opener);
    return screen.findByRole("dialog");
  };
  return { ...server, opener, open, qc, invalidate };
}

const approvals = (sent: { url: string; body: unknown }[]) =>
  sent.filter((s) => s.url.endsWith("/approve")).map((s) => s.body);
const approve = (dialog: HTMLElement) => within(dialog).findByRole("button", { name: /^Write covers to/ });

describe("the cover list", () => {
  it("shows each album with release, image, tracks and space, and the left out with why", async () => {
    const { open } = setup();
    const dialog = await open();
    const ready = await within(dialog).findByRole("list", { name: "Albums to write" });
    const rows = within(ready).getAllByRole("listitem");
    expect(rows).toHaveLength(2);
    expect(rows[0]).toHaveTextContent(/Lantern.*The Vessels/);
    expect(rows[0]).toHaveTextContent("00000000-0000-4000-8000-000000000001");
    expect(rows[0]).toHaveTextContent(/2 tracks and cover\.jpg/);
    expect(rows[0]).toHaveTextContent(/recovery 2\.0 KB/i);
    expect(within(rows[0]!).getByRole("img")).toHaveAttribute(
      "src",
      "/api/cover-rule/runs/c1/albums/a1/image",
    );
    const out = within(dialog).getByRole("list", { name: "Albums left out" });
    expect(out).toHaveTextContent(/Painted.*A track already carries a picture/);
    expect(dialog).toHaveTextContent(/front cover of its confirmed release/i);
    expect(dialog).toHaveTextContent(/restore/i);
    expect(dialog).toHaveTextContent(/6 files/);
    expect(dialog).toHaveTextContent(/4\.0 KB needed, 10\.0 MB free/);
    expect(dialog).toHaveTextContent(/up to 3\.0 MB .*2\.0 GB free/);
  });

  it("approves the list by its digest, naming no subset when all are ticked", async () => {
    const { open, sent, invalidate } = setup();
    const dialog = await open();
    const button = await approve(dialog);
    expect(button).toHaveTextContent("Write covers to 2 albums");
    fireEvent.click(button);
    await waitFor(() => expect(approvals(sent)).toEqual([{ digest: "list1" }]));
    expect(invalidate).not.toHaveBeenCalled();
  });

  it("approves a subset by album id", async () => {
    const { open, sent } = setup();
    const dialog = await open();
    fireEvent.click(await within(dialog).findByRole("checkbox", { name: /Twins/ }));
    const button = await approve(dialog);
    expect(button).toHaveTextContent("Write covers to 1 album");
    expect(dialog).toHaveTextContent(/3 files/);
    fireEvent.click(button);
    await waitFor(() => expect(approvals(sent)).toEqual([{ digest: "list1", albums: ["a1"] }]));
  });

  it("approves nothing with no album ticked, nor on Enter", async () => {
    const { open, writes } = setup();
    const dialog = await open();
    await approve(dialog);
    const box = within(dialog).getByRole("checkbox", { name: /Lantern/ });
    box.focus();
    fireEvent.keyDown(box, { key: "Enter" });
    fireEvent.keyPress(box, { key: "Enter", charCode: 13 });
    expect(writes()).toEqual([]);
    fireEvent.click(box);
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /Twins/ }));
    expect(await approve(dialog)).toBeDisabled();
  });

  it("reads a changed list again and asks again", async () => {
    let reads = 0;
    const { open, sent } = setup({
      "/api/cover-rule/runs/c1": () => coverList(LISTED, { digest: `list${++reads}` }),
      "POST /api/cover-rule/runs/c1/approve": (s: { body: unknown }) =>
        (s.body as { digest: string }).digest === "list1"
          ? Response.json({ detail: "changed", reason: "list_changed" }, { status: 409 })
          : coverRun({ state: "running" }),
    });
    const dialog = await open();
    fireEvent.click(await approve(dialog));
    await within(dialog).findByText(/The list changed/);
    await waitFor(() => expect(reads).toBe(2));
    await waitFor(async () => expect(await approve(dialog)).toBeEnabled());
    fireEvent.click(await approve(dialog));
    await waitFor(() => expect(approvals(sent)).toEqual([{ digest: "list1" }, { digest: "list2" }]));
  });

  it("does not move when an event refreshes the runs", async () => {
    let reads = 0;
    const { open, qc } = setup({ "/api/cover-rule/runs/c1": () => (reads++, coverList(LISTED)) });
    const dialog = await open();
    await approve(dialog);
    await act(() => qc.invalidateQueries({ queryKey: ["cover-runs"] }));
    await act(() => qc.invalidateQueries({ queryKey: ["cover-rule"] }));
    expect(reads).toBe(1);
  });

  it("discards the list and gives the focus back", async () => {
    const { open, writes, opener } = setup();
    const dialog = await open();
    fireEvent.click(await within(dialog).findByRole("button", { name: "Discard the list" }));
    await waitFor(() => expect(writes()).toEqual(["POST /api/cover-rule/runs/c1/cancel"]));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(document.activeElement).toBe(opener);
  });

  it("shows progress while a list is prepared", async () => {
    setup({
      "/api/cover-rule/runs": {
        runs: [coverRun({ state: "evaluating", counts: coverCounts({ pending: 3, leftOut: 1 }) })],
      },
    }).opener.click();
    const dialog = await screen.findByRole("dialog");
    const bar = await within(dialog).findByRole("progressbar");
    expect(bar).toHaveAttribute("aria-valuetext", "Looked at 1 of 4 albums.");
    expect(within(dialog).queryByRole("button", { name: /^Write covers/ })).toBeNull();
    expect(within(dialog).getByRole("button", { name: "Stop and discard" })).toBeVisible();
  });

  it("asks for a list of a scope, and only on a click", async () => {
    const { open, sent, writes } = setup(
      {
        "/api/cover-rule/runs": { runs: [] },
        "POST /api/cover-rule/prepare": coverList([], { id: "c1", state: "evaluating", digest: undefined }),
      },
      { runId: null, scope: { albums: ["a1", "a2"] } },
    );
    const dialog = await open();
    const start = await within(dialog).findByRole("button", { name: "Prepare the list" });
    expect(dialog).toHaveTextContent(/2 selected albums/);
    expect(writes()).toEqual([]);
    await waitFor(() => expect(start).toBeEnabled());
    fireEvent.click(start);
    await waitFor(() =>
      expect(sent.find((s) => s.url === "/api/cover-rule/prepare")?.body).toEqual({
        scope: { albums: ["a1", "a2"] },
      }),
    );
  });

  it("says a running list can be stopped before its next album", async () => {
    const { open, sent } = setup({
      "/api/cover-rule/runs": {
        runs: [coverRun({ state: "running", counts: coverCounts({ written: 1, eligible: 1 }) })],
      },
      "POST /api/cover-rule/runs/c1/stop": coverRun({ state: "done" }),
    });
    const dialog = await open();
    fireEvent.click(await within(dialog).findByRole("button", { name: "Stop writing" }));
    await waitFor(() => expect(sent.some((s) => s.url === "/api/cover-rule/runs/c1/stop")).toBe(true));
  });
});
