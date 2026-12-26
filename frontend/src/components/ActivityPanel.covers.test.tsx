/** The cover rule's lists and runs in Activity (spec 021, US5). */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

import CoverRuns from "@/components/CoverRuns";
import { serveAutomation, type Answer } from "@/test/automationServer";
import { coverAlbum, coverCounts, coverList, coverRun, coverStatus } from "@/test/covers";

afterEach(() => vi.unstubAllGlobals());

const ALBUMS = [
  coverAlbum({ outcome: "written", files: [{ name: "01.flac", state: "written" }], sidecar: "written" }),
  coverAlbum({
    albumId: "a2",
    title: "Half",
    outcome: "partly_done",
    reason: "content_changed",
    files: [
      { name: "01.flac", state: "written" },
      { name: "02.flac", state: "different" },
    ],
  }),
  coverAlbum({ albumId: "a3", title: "Painted", outcome: "left_out", reason: "embedded_art", tracks: 0 }),
];
const DONE = coverRun({
  state: "done",
  counts: coverCounts({ written: 1, partlyDone: 1, leftOut: 1 }),
  restorable: true,
  recoveryBytes: 4096,
});

function setup(extra: Record<string, Answer> = {}, run = DONE) {
  const server = serveAutomation({
    "/api/cover-rule": coverStatus({ state: "active", recovery: { bytes: 4096, runs: 1 } }),
    "/api/cover-rule/runs": { runs: [run] },
    "/api/cover-rule/runs/c1": coverList(ALBUMS, { ...run, digest: undefined }),
    "POST /api/cover-rule/pause": coverStatus({ state: "paused" }),
    "POST /api/cover-rule/runs/c1/albums/a1/restore": {
      files: [{ name: "01.flac", result: "left_edited" }],
      sidecar: "restored",
      damaged: false,
    },
    "POST /api/cover-rule/runs/c1/albums/a2/keep": run,
    "POST /api/cover-rule/runs/c1/discard-recovery": run,
    ...extra,
  });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const invalidate = vi.spyOn(qc, "invalidateQueries");
  const navigated = vi.fn();
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <CoverRuns onNavigate={navigated} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return { ...server, qc, invalidate, navigated };
}

const region = () => screen.getByRole("region", { name: "Cover rule" });
const albums = async () => {
  fireEvent.click(await screen.findByRole("button", { name: /Show albums/ }));
  const list = await screen.findByRole("list", { name: /Albums of the run/ });
  // The albums, not the files listed under one of them.
  return Array.from(list.children) as HTMLElement[];
};

describe("the cover rule's runs in Activity", () => {
  it("lists a run with time, state, counts and the space kept", async () => {
    setup();
    const list = await screen.findByRole("list", { name: "Cover runs" });
    expect(list).toHaveTextContent(/After a scan.*Done/);
    expect(list).toHaveTextContent("1 written, 1 partly done, 1 left out.");
    await waitFor(() => expect(region()).toHaveTextContent(/Recovery information: 4\.0 KB for 1 run/));
  });

  it("offers a waiting list", async () => {
    setup({}, coverRun());
    const list = await screen.findByRole("list", { name: "Cover runs" });
    expect(list).toHaveTextContent(/Waiting for your approval/);
    fireEvent.click(within(list).getByRole("button", { name: /Review the list/ }));
    expect(await screen.findByRole("dialog")).toBeVisible();
  });

  it("says each album's reason and, partly done, each file's state and both ways out", async () => {
    setup();
    const [written, half, painted] = await albums();
    expect(written).toHaveTextContent(/Lantern.*Cover written/);
    expect(within(written!).getByRole("button", { name: /Restore/ })).toBeVisible();
    expect(within(written!).queryByRole("button", { name: /Keep/ })).toBeNull();
    expect(half).toHaveTextContent(/Partly done/);
    expect(half).toHaveTextContent(/A file changed after the list was shown/);
    expect(half).toHaveTextContent(/01\.flac: written/);
    expect(half).toHaveTextContent(/02\.flac: changed by something else/);
    expect(within(half!).getByRole("button", { name: /Restore/ })).toBeVisible();
    expect(within(half!).getByRole("button", { name: /Keep it as it is/ })).toBeVisible();
    expect(painted).toHaveTextContent(/Left out.*A track already carries a picture/);
    expect(within(painted!).queryByRole("button")).toBeNull();
  });

  it("restores, says what it left, and keeps the focus on the album", async () => {
    const { sent, invalidate } = setup();
    const [written] = await albums();
    const button = within(written!).getByRole("button", { name: /Restore/ });
    button.focus();
    fireEvent.click(button);
    await waitFor(() => expect(written).toHaveTextContent(/Left as they are: 01\.flac \(edited since\)/));
    expect(sent.filter((s) => s.method === "POST").map((s) => s.url)).toEqual([
      "/api/cover-rule/runs/c1/albums/a1/restore",
    ]);
    expect(invalidate).not.toHaveBeenCalled();
    expect(written!.contains(document.activeElement)).toBe(true);
  });

  it("lists both discs of a set merged since, though they are one album now", async () => {
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    const discs = ["Lantern (Disc 1)", "Lantern (Disc 2)"].map((title) => coverAlbum({ title, outcome: "written" }));
    setup({ "/api/cover-rule/runs/c1": coverList(discs, { ...DONE, digest: undefined }) });
    const rows = await albums();
    expect(rows.map((r) => within(r).getByRole("link").textContent)).toEqual(discs.map((d) => d.title));
    expect(errors).not.toHaveBeenCalled();
    errors.mockRestore();
  });

  it("says why a restore was refused", async () => {
    setup({
      "POST /api/cover-rule/runs/c1/albums/a1/restore": Response.json(
        { detail: "The album is Missing. Restore it once it is back.", reason: "album_missing" },
        { status: 409 },
      ),
    });
    const [written] = await albums();
    fireEvent.click(within(written!).getByRole("button", { name: /Restore/ }));
    expect(await within(written!).findByRole("alert")).toHaveTextContent(/Missing/);
  });

  it("keeps a partly done album as it is", async () => {
    const { sent } = setup();
    const [, half] = await albums();
    fireEvent.click(within(half!).getByRole("button", { name: /Keep it as it is/ }));
    await waitFor(() => expect(sent.some((s) => s.url.endsWith("/albums/a2/keep"))).toBe(true));
  });

  it("discards recovery only after naming what can no longer be restored", async () => {
    const { sent } = setup();
    const discard = await screen.findByRole("button", { name: /Discard recovery information/ });
    fireEvent.click(discard);
    const confirm = await screen.findByRole("group", { name: "Confirm discarding" });
    await waitFor(() => expect(confirm).toHaveTextContent(/Lantern/));
    expect(confirm).toHaveTextContent(/Half/);
    expect(confirm).toHaveTextContent(/can no longer be restored/);
    expect(confirm).not.toHaveTextContent(/Painted/);
    fireEvent.click(within(confirm).getByRole("button", { name: "Keep it" }));
    expect(sent.filter((s) => s.method === "POST")).toEqual([]);
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("button", { name: /Discard recovery/ })));
    fireEvent.click(screen.getByRole("button", { name: /Discard recovery/ }));
    const again = await screen.findByRole("group", { name: "Confirm discarding" });
    await waitFor(() => expect(within(again).getByRole("button", { name: "Discard" })).toBeEnabled());
    fireEvent.click(within(again).getByRole("button", { name: "Discard" }));
    await waitFor(() =>
      expect(sent.find((s) => s.url.endsWith("/discard-recovery"))?.body).toEqual({ confirm: true }),
    );
  });

  it("offers no restore for another library", async () => {
    setup({}, { ...DONE, here: false, restorable: false });
    const [written] = await albums();
    expect(within(written!).queryByRole("button", { name: /Restore/ })).toBeNull();
    expect(screen.getByRole("list", { name: "Cover runs" })).toHaveTextContent(/another library/i);
  });

  it("stops a running run and pauses the rule without losing the focus", async () => {
    const running = coverRun({ state: "running", counts: coverCounts({ eligible: 2 }) });
    const { sent, qc } = setup({ "POST /api/cover-rule/runs/c1/stop": running }, running);
    fireEvent.click(await screen.findByRole("button", { name: /Stop/ }));
    await waitFor(() => expect(sent.some((s) => s.url.endsWith("/c1/stop"))).toBe(true));
    const pause = screen.getByRole("button", { name: "Pause" });
    pause.focus();
    fireEvent.click(pause);
    await act(async () => void qc.setQueryData(["cover-rule"], coverStatus({ state: "paused" })));
    await waitFor(() => expect(region().contains(document.activeElement)).toBe(true));
    expect(region()).toHaveTextContent(/Paused/);
  });
});
