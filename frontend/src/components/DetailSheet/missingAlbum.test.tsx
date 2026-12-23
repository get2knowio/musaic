/**
 * The album panel for a Missing album (#195): one message, one action.
 * Sections the backend cannot serve without the files (tracks, analysis,
 * My Tags, findings, corrections, the Cover control) are absent; "Remove from
 * library" asks in a dialog, then sends DELETE /api/albums/{id} and closes.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import AlbumPanel from "./index";
import { noteScanEvent, resetScanActivity } from "@/lib/scanActivity";
import { resetScanSession } from "@/lib/scanSession";
import { resetApplyRegistryForTests } from "@/lib/applyRegistry";
import { makeAlbum, makeJob } from "@/test/fixtures";
import type { Album, AppConfig, Job } from "@/lib/types";
import { toast } from "sonner";

const MISSING: Album = makeAlbum({
  id: "gone",
  title: "Gone Album",
  path: "/music/Artist - Gone Album [FLAC]",
  track_count: 4,
  missing_since: "2026-11-01T10:00:00Z",
});

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
}

let fetchMock: ReturnType<typeof vi.fn>;

let scanStatus: string;
let research: unknown[];
/** The album as the server has it now. */
let stored: Album;

beforeEach(() => {
  resetApplyRegistryForTests();
  resetScanActivity();
  resetScanSession();
  scanStatus = "idle";
  research = [];
  stored = MISSING;
  fetchMock = vi.fn(async (url: string, init?: RequestInit) => {
    if (url === "/api/albums/gone" && init?.method === "DELETE") {
      return json({ ok: true, deleted_album_id: "gone" });
    }
    if (url === "/api/albums/gone") return json(stored);
    if (url === "/api/scan/status") return json({ status: scanStatus, total: 0, scanned: 0, error: null });
    if (url === "/api/scan/start") return json({ status: "running", total: 0, scanned: 0, error: null });
    if (url === "/api/research/work") return json(research);
    return json({ detail: "not found" }, 404);
  });
  vi.stubGlobal("fetch", fetchMock);
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

function renderPanel(album: Album, jobs: Job[] = [], lastScanned: string | null = null) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["config"], { library_dir: "/music", exists: true } as AppConfig);
  qc.setQueryData(["jobs"], jobs);
  const onClose = vi.fn();
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <AlbumPanel album={album} onClose={onClose} lastScanned={lastScanned} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return { onClose, qc };
}

const START = { type: "start", library_dir: "/music", total: 8, cached_count: 8, force: false } as const;
const panel = () => screen.getByRole("complementary");
const notice = () => within(panel()).getByRole("group", { name: "Folder not found" });
const result = () => within(panel()).getByRole("status", { name: "Check result" });
const starts = () => fetchMock.mock.calls.filter(([url]) => url === "/api/scan/start");
const checkAgain = () => within(panel()).getByRole("button", { name: "Check again" });
const openRemoval = async () => {
  fireEvent.click(within(panel()).getByRole("button", { name: "Remove from library…" }));
  return screen.findByRole("dialog");
};
const confirmRemoval = (dialog: HTMLElement) =>
  fireEvent.click(within(dialog).getByRole("button", { name: "Remove from library" }));
const deleteCalls = () =>
  fetchMock.mock.calls.filter(([, init]) => (init as RequestInit | undefined)?.method === "DELETE");

describe("album panel for a Missing album", () => {
  it("says once that the folder is missing, where and since when, without promising an automatic return", () => {
    renderPanel(MISSING);
    expect(notice()).toHaveTextContent("Folder not found");
    expect(notice()).toHaveTextContent(
      `The library scan on ${new Date(MISSING.missing_since!).toLocaleDateString()} did not find this album at /music/Artist - Gone Album [FLAC].`,
    );
    expect(notice()).toHaveTextContent("If the folder is back at that path, the next scan brings the album back");
    expect(notice()).toHaveTextContent("A folder moved or renamed inside the library is added as a separate album");
    expect(panel()).not.toHaveTextContent(/automatically|no action needed|Re-mount/i);
  });

  it("shows only what is stored: no tracks, analysis, My Tags, findings or cover upload", () => {
    renderPanel(MISSING);
    expect(within(panel()).getByText("Album info")).toBeInTheDocument();
    // The hero keeps the stored track count; nothing contradicts it.
    expect(panel()).toHaveTextContent("4 tracks");
    expect(within(panel()).queryByText("Tracks")).toBeNull();
    expect(panel()).not.toHaveTextContent("0 tracks");
    expect(within(panel()).queryByText("Audio analysis")).toBeNull();
    expect(within(panel()).queryByText("My Tags")).toBeNull();
    expect(within(panel()).queryByRole("button", { name: /cover/i })).toBeNull();
    expect(within(panel()).queryByRole("button", { name: /Apply|Discard|Request research/ })).toBeNull();
    // The hero shows the cached thumbnail, not the full cover read from disk.
    const img = panel().querySelector("img");
    expect(img?.getAttribute("src")).toMatch(/^\/api\/albums\/gone\/cover(\?|$)/);
    expect(img?.getAttribute("src")).not.toContain("size=full");
  });

  it("does not offer a job's result or a retry: neither could be applied", () => {
    renderPanel(MISSING, [
      makeJob({
        id: "j-failed",
        album_id: "gone",
        status: "failed" as Job["status"],
        error: "boom",
      }),
    ]);
    expect(within(panel()).queryByText("Last attempt failed")).toBeNull();
    expect(within(panel()).queryByRole("button", { name: /Retry/ })).toBeNull();
  });

  it("Remove asks first; Cancel sends nothing and returns focus to the button", async () => {
    renderPanel(MISSING);
    const remove = within(panel()).getByRole("button", { name: "Remove from library…" });
    remove.focus();
    fireEvent.click(remove);

    const dialog = await screen.findByRole("dialog", { name: "Remove “Gone Album” from Musaic?" });
    expect(dialog).toHaveTextContent("This removes Musaic's record of this one album. No other album is affected.");
    expect(dialog).toHaveTextContent("its MusicBrainz match, and the matches you rejected for it");
    expect(dialog).toHaveTextContent("its audio fingerprints");
    expect(dialog).toHaveTextContent("Musaic's copy of the My Tags on its tracks");
    expect(dialog).toHaveTextContent("Your music files and folders are not touched.");
    expect(dialog).toHaveTextContent("Findings and research history recorded for this album stay");
    expect(dialog).toHaveTextContent("Its My Tags come back if the small file that holds them is still in the folder.");
    expect(dialog).not.toHaveTextContent(/blocklist/i);
    // A destructive confirm starts on Cancel.
    const cancel = within(dialog).getByRole("button", { name: "Cancel" });
    expect(document.activeElement).toBe(cancel);

    fireEvent.click(cancel);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(deleteCalls()).toHaveLength(0);
    expect(document.activeElement).toBe(remove);
  });

  it("confirming sends DELETE /api/albums/{id} and closes the panel", async () => {
    const { onClose } = renderPanel(MISSING);
    fireEvent.click(within(panel()).getByRole("button", { name: "Remove from library…" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove from library" }));

    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(deleteCalls()).toHaveLength(1);
    expect(deleteCalls()[0][0]).toBe("/api/albums/gone");
    expect(toast.success).toHaveBeenCalledWith("Removed from library", expect.anything());
  });

  it("Escape cancels: nothing is sent and focus returns", async () => {
    renderPanel(MISSING);
    const remove = within(panel()).getByRole("button", { name: "Remove from library…" });
    remove.focus();
    const dialog = await openRemoval();
    fireEvent.keyDown(dialog, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(deleteCalls()).toHaveLength(0);
    expect(document.activeElement).toBe(remove);
  });

  it.each(["running", "cancelling"])("refuses while a scan is %s, sending nothing", async (status) => {
    scanStatus = status;
    renderPanel(MISSING);
    const dialog = await openRemoval();
    confirmRemoval(dialog);
    await waitFor(() =>
      expect(within(dialog).getByRole("alert")).toHaveTextContent("A scan is running"),
    );
    expect(deleteCalls()).toHaveLength(0);
  });

  it("refuses while research for the album is unresolved", async () => {
    research = [{ workId: "w1", albumId: "gone", state: "queued" }];
    renderPanel(MISSING);
    const dialog = await openRemoval();
    confirmRemoval(dialog);
    await waitFor(() => expect(within(dialog).getByRole("alert")).toHaveTextContent("research"));
    expect(deleteCalls()).toHaveLength(0);
  });

  it("refuses when the folder is back although the panel does not know yet", async () => {
    stored = { ...MISSING, missing_since: null };
    renderPanel(MISSING);
    const dialog = await openRemoval();
    confirmRemoval(dialog);
    await waitFor(() => expect(within(dialog).getByRole("alert")).toHaveTextContent("folder is back"));
    expect(deleteCalls()).toHaveLength(0);
  });

  it("closes the confirmation when the album returns, for good", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
    const at = (album: Album) => (
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <AlbumPanel album={album} onClose={vi.fn()} lastScanned={null} />
        </MemoryRouter>
      </QueryClientProvider>
    );
    const { rerender } = render(at(MISSING));
    await openRemoval();
    rerender(at({ ...MISSING, missing_since: null }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    rerender(at(MISSING));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(deleteCalls()).toHaveLength(0);
  });

  it.each([
    [404, "Album 'gone' not in cache"],
    // A scan started between the window's own check and the request.
    [409, "A library scan is running. Wait for it to finish, then remove the album."],
  ])("a refusal by the server (%i) is shown in the dialog, which stays open", async (status, detail) => {
    const answers = fetchMock.getMockImplementation() as (url: string, init?: RequestInit) => Promise<Response>;
    fetchMock.mockImplementation(async (url: string, init?: RequestInit) =>
      init?.method === "DELETE" ? json({ detail }, status) : answers(url, init),
    );
    const { onClose } = renderPanel(MISSING);
    fireEvent.click(within(panel()).getByRole("button", { name: "Remove from library…" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove from library" }));

    await waitFor(() =>
      expect(within(dialog).getByRole("alert")).toHaveTextContent(detail),
    );
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("a Present album shows none of this", () => {
    renderPanel(makeAlbum({ id: "here", title: "Here" }));
    expect(within(panel()).queryByText("Folder not found")).toBeNull();
    expect(within(panel()).queryByRole("button", { name: /Remove from library/ })).toBeNull();
    expect(within(panel()).getByText("Tracks")).toBeInTheDocument();
    expect(within(panel()).getByRole("button", { name: "Change cover" })).toBeInTheDocument();
  });

  it("offers no removal and no check for a Present album", () => {
    renderPanel(makeAlbum({ id: "here" }));
    expect(within(panel()).queryByRole("button", { name: /Check again|Remove from library/ })).toBeNull();
  });
});

describe("Check again", () => {
  it("says when the folder was last checked, and 'not known' without a saved scan", () => {
    renderPanel(MISSING, [], "2026-11-20T09:00:00Z");
    expect(notice()).toHaveTextContent(`Last checked ${new Date("2026-11-20T09:00:00Z").toLocaleString()}`);
  });

  it("says 'not known'", () => {
    renderPanel(MISSING);
    expect(notice()).toHaveTextContent("Last checked: not known");
    expect(checkAgain()).toHaveAccessibleDescription("Scans your music folder again to look for this album.");
    expect(result()).toBeEmptyDOMElement();
  });

  it("starts one scan however often it is activated, and shows progress without announcing it", async () => {
    renderPanel(MISSING);
    fireEvent.click(checkAgain());
    fireEvent.click(checkAgain());
    await waitFor(() => expect(starts()).toHaveLength(1));
    act(() => {
      noteScanEvent(START);
      noteScanEvent({ type: "progress", scanned: 3, total: 8 });
    });
    expect(notice()).toHaveTextContent("Scanning: 3 of 8 folders");
    expect(result()).toBeEmptyDOMElement();
    fireEvent.click(checkAgain());
    expect(starts()).toHaveLength(1);
  });

  it("joins a running scan", async () => {
    act(() => noteScanEvent(START));
    const { qc } = renderPanel(MISSING);
    fireEvent.click(checkAgain());
    await act(async () => {});
    expect(starts()).toHaveLength(0);
    act(() => noteScanEvent({ type: "done", count: 8, marked_missing_count: 1, scanned_at: "x" } as never));
    act(() => void qc.setQueryData(["albums-snapshot"], [MISSING]));
    await waitFor(() => expect(result()).toHaveTextContent("Still not found."));
  });

  it("says it is still not found after a saved scan", async () => {
    const { qc } = renderPanel(MISSING, [], "2026-11-20T09:00:00Z");
    fireEvent.click(checkAgain());
    await waitFor(() => expect(starts()).toHaveLength(1));
    act(() => noteScanEvent({ type: "done", count: 7, marked_missing_count: 1, scanned_at: "x" } as never));
    act(() => void qc.setQueryData(["albums-snapshot"], [MISSING]));
    await waitFor(() =>
      expect(result()).toHaveTextContent(
        `Still not found. Last checked ${new Date("2026-11-20T09:00:00Z").toLocaleString()}.`,
      ),
    );
  });

  it("does not call the album missing before the list was read again, nor when the scan found it", async () => {
    const { qc } = renderPanel(MISSING);
    fireEvent.click(checkAgain());
    await waitFor(() => expect(starts()).toHaveLength(1));
    act(() => noteScanEvent({ type: "done", count: 8, marked_missing_count: 0, scanned_at: "x" } as never));
    expect(result()).toBeEmptyDOMElement();
    act(() => void qc.setQueryData(["albums-snapshot"], [{ ...MISSING, missing_since: null }]));
    expect(result()).toBeEmptyDOMElement();
  });

  it.each(["cancelled", "aborted", "error"] as const)(
    "says the check did not finish when the scan ends %s",
    async (type) => {
      renderPanel(MISSING);
      fireEvent.click(checkAgain());
      await waitFor(() => expect(starts()).toHaveLength(1));
      act(() => noteScanEvent({ type, detail: "the folder went away" } as never));
      await waitFor(() =>
        expect(result()).toHaveTextContent(
          "The check did not finish: the folder went away. Nothing was changed.",
        ),
      );
    },
  );
});

describe("opened from Review", () => {
  it("keeps the research card, whose result can still be discarded", () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
    qc.setQueryData(["config"], { library_dir: "/music", exists: true } as AppConfig);
    const job = makeJob({ id: "g1", album_id: "gone", status: "completed", result: { delegated: true } as Job["result"] });
    qc.setQueryData(["jobs"], [job]);
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <AlbumPanel album={MISSING} onClose={vi.fn()} lastScanned={null} decisionFirst />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    expect(panel().querySelector('[data-job-id="g1"]')).toBeTruthy();
  });

  it("lands on the Missing notice and reads nothing more", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
    qc.setQueryData(["config"], { library_dir: "/music", exists: true } as AppConfig);
    qc.setQueryData(["jobs"], []);
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <AlbumPanel album={MISSING} onClose={vi.fn()} lastScanned={null} decisionFirst />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    await waitFor(() => expect(document.activeElement).toBe(notice()));
    expect(screen.queryByRole("heading", { name: "To decide" })).toBeNull();
    expect(fetchMock.mock.calls.filter(([, init]) => init?.method && init.method !== "GET")).toEqual([]);
  });
});
