/**
 * The Library album list follows ["albums-snapshot"] while no scan runs
 * (public issue: an uploaded cover did not appear until Library was
 * reopened). A snapshot fetched after the list settled replaces it; an
 * older cached snapshot does not; nothing is replaced during a scan.
 */
import { beforeEach, afterEach, describe, it, expect, vi } from "vitest";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode, type ReactNode } from "react";

const toast = vi.hoisted(() =>
  Object.assign(vi.fn(), { warning: vi.fn(), error: vi.fn(), success: vi.fn() }),
);
vi.mock("sonner", () => ({ toast }));

import { useScanStream } from "@/hooks/useScanStream";
import { useScanFollower } from "@/hooks/useScanFollower";
import { resetScanSession, startScan } from "@/lib/scanSession";
import { getScanActivity, resetScanActivity } from "@/lib/scanActivity";
import { MockEventSource } from "@/test/setup";
import { makeAlbum } from "@/test/fixtures";
import {
  follows,
  installScanServer,
  liveFollow,
  openedStreams,
  scanPosts,
  starts,
  type ScanServer,
} from "@/test/scanServer";

let server: ScanServer;

function mount(qc: QueryClient, opts: { strict?: boolean; app?: boolean } = {}) {
  const wrapper = ({ children }: { children: ReactNode }) => {
    const tree = <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
    return opts.strict ? <StrictMode>{tree}</StrictMode> : tree;
  };
  return renderHook(() => useScanStream({ enabled: true }), { wrapper });
}

/** The Library page's hook, with a scan already asked for. */
function setup() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const hook = mount(qc);
  void startScan("startup");
  return { qc, hook };
}

beforeEach(() => {
  resetScanSession();
  resetScanActivity();
  toast.mockClear();
  toast.warning.mockClear();
  server = installScanServer([makeAlbum({ id: "a", has_embedded_cover: false, cover_file: null })]);
});
afterEach(() => vi.unstubAllGlobals());

/** The hook reads the scan's events. */
const reading = () => waitFor(() => expect(liveFollow()).toBeDefined());
const emit = (type: string, data?: unknown) => act(() => liveFollow()!.emit(type, data));
const tick = () => act(() => new Promise<void>((r) => setTimeout(r, 10)));

async function finishScan() {
  await reading();
  await tick();
  emit("done", { count: server.albums.length, marked_missing_count: 0, scanned_at: "2" });
}

describe("useScanStream and starting a scan", () => {
  it("mounting starts nothing, also twice (dev StrictMode)", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const hook = mount(qc, { strict: true });
    await waitFor(() => expect(hook.result.current.albums).toHaveLength(1));
    await tick();
    expect(scanPosts(server)).toHaveLength(0);
    expect(MockEventSource.instances.filter((e) => e.url.startsWith("/api/scan/"))).toHaveLength(0);
  });

  it("one start for a chosen folder, across remounts and a visit elsewhere", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    await startScan("folder-chosen");
    const first = mount(qc);
    await reading();
    first.unmount();
    const second = mount(qc);
    await reading();
    await tick();
    emit("done", { count: 1, marked_missing_count: 0, scanned_at: "2" });
    await waitFor(() => expect(second.result.current.scan.status).toBe("done"));
    second.unmount();
    const opened = follows().length;
    const third = mount(qc);
    await waitFor(() => expect(third.result.current.albums).toHaveLength(1));
    await tick();
    expect(third.result.current.scan.status).toBe("done");
    expect(follows()).toHaveLength(opened);
    expect(starts(server)).toHaveLength(1);
    expect(openedStreams()).toHaveLength(0);
  });

  /** The page and the app's follower, as they run together. */
  function inApp() {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={qc}>{children}</QueryClientProvider>
    );
    return renderHook(
      () => {
        useScanFollower();
        return useScanStream({ enabled: true });
      },
      { wrapper },
    );
  }

  it("lost during a scan: asks for the state, then follows; never starts", async () => {
    const hook = inApp();
    await act(async () => void (await startScan("startup")));
    await reading();
    await tick();
    emit("start", { library_dir: "/music", total: 3, cached_count: 1, force: false });
    const before = server.requests.length;
    const opened = follows().length;
    emit("error");
    await waitFor(() => expect(follows().length).toBeGreaterThan(opened));
    expect(server.requests.slice(before)).toEqual(["GET /api/scan/status"]);
    expect(hook.result.current.scan.status).toBe("scanning");
    expect(scanPosts(server)).toHaveLength(1);
    expect(openedStreams()).toHaveLength(0);
  });

  it("a stream that keeps breaking after its replay is not reopened forever", async () => {
    const hook = inApp();
    await act(async () => void (await startScan("startup")));
    await reading();
    await tick();
    server.status = { status: "running", total: 3, scanned: 1, error: null };
    for (let i = 0; i < 5; i++) {
      if (!liveFollow()) break;
      emit("start", { library_dir: "/music", total: 3, cached_count: 1, force: false });
      emit("error");
      await tick();
    }
    expect(liveFollow()).toBeUndefined();
    expect(hook.result.current.scan.status).toBe("lost");
    expect(scanPosts(server)).toHaveLength(1);
  });

  it("lost just as the scan ended: the replay shows its outcome, counts and skipped items", async () => {
    const hook = inApp();
    await act(async () => void (await startScan("startup")));
    await reading();
    await tick();
    emit("start", { library_dir: "/music", total: 2, cached_count: 1, force: false });
    server.status = { status: "done", total: 2, scanned: 2, error: null };
    const before = server.requests.length;
    const opened = follows().length;
    emit("error");
    await waitFor(() => expect(follows().length).toBeGreaterThan(opened));
    expect(server.requests[before]).toBe("GET /api/scan/status");
    await tick();
    emit("start", { library_dir: "/music", total: 2, cached_count: 1, force: false });
    await tick();
    emit("album", makeAlbum({ id: "new", _status: "fresh" }));
    emit("done", { count: 2, marked_missing_count: 1, scanned_at: "3", skipped_non_utf8_count: 2 });
    await waitFor(() => expect(hook.result.current.scan.status).toBe("done"));
    expect(hook.result.current.scan.freshCount).toBe(1);
    expect(hook.result.current.scan.markedMissingCount).toBe(1);
    expect(getScanActivity().skipped).toBe(2);
    expect(scanPosts(server)).toHaveLength(1);
    expect(openedStreams()).toHaveLength(0);
  });

  it("a forced rescan does not empty the list", async () => {
    const hook = inApp();
    await waitFor(() => expect(hook.result.current.albums).toHaveLength(1));
    const { rescanAll } = await import("@/lib/scanSession");
    await act(async () => void (await rescanAll()));
    await reading();
    await tick();
    expect(hook.result.current.albums.map((a) => a.id)).toEqual(["a"]);
    emit("start", { library_dir: "/music", total: 1, cached_count: 0, force: true });
    expect(hook.result.current.albums.map((a) => a.id)).toEqual(["a"]);
  });
});

describe("useScanStream follows the albums snapshot", () => {
  it("takes a snapshot fetched after the scan settled", async () => {
    const { qc, hook } = setup();
    await finishScan();
    await waitFor(() => expect(hook.result.current.scan.status).toBe("done"));
    expect(hook.result.current.albums[0].has_embedded_cover).toBe(false);

    // The server changes the album (cover upload) and the bus invalidates.
    server.albums = [makeAlbum({ id: "a", has_embedded_cover: true, dir_mtime: 99 })];
    await new Promise((r) => setTimeout(r, 5));
    await act(async () => {
      await qc.invalidateQueries({ queryKey: ["albums-snapshot"] });
    });
    await waitFor(() => expect(hook.result.current.albums[0].has_embedded_cover).toBe(true));
    expect(hook.result.current.albums[0].dir_mtime).toBe(99);
    expect(hook.result.current.snapshotSyncs).toBe(1);
  });

  it("drops an album the server no longer lists", async () => {
    const { qc, hook } = setup();
    await finishScan();
    await waitFor(() => expect(hook.result.current.albums).toHaveLength(1));
    server.albums = [];
    await new Promise((r) => setTimeout(r, 5));
    await act(async () => {
      await qc.invalidateQueries({ queryKey: ["albums-snapshot"] });
    });
    await waitFor(() => expect(hook.result.current.albums).toHaveLength(0));
  });

  it("does not replace the list while a scan runs, nor with an older snapshot", async () => {
    const { qc, hook } = setup();
    await reading();
    await tick();
    // A snapshot lands mid-scan with a row the stream has not announced.
    server.albums = [makeAlbum({ id: "stale" })];
    await act(async () => {
      await qc.invalidateQueries({ queryKey: ["albums-snapshot"] });
    });
    act(() => liveFollow()!.emit("album", makeAlbum({ id: "fresh" })));
    await new Promise((r) => setTimeout(r, 5));
    act(() => liveFollow()!.emit("done", { count: 1, scanned_at: 2 }));
    await waitFor(() => expect(hook.result.current.scan.status).toBe("done"));
    expect(hook.result.current.albums.map((a) => a.id)).toContain("fresh");
    expect(hook.result.current.albums.map((a) => a.id)).not.toContain("stale");
    expect(hook.result.current.snapshotSyncs).toBe(0);
  });
});

describe("useScanStream: an album the scan adopted under a new id", () => {
  it("drops the old id's row, keeps the new one, and counts nothing missing", async () => {
    server.albums = [makeAlbum({ id: "old", path: "/music/Artist - A" })];
    const { hook } = setup();
    await reading();
    await tick();
    await waitFor(() => expect(hook.result.current.albums).toHaveLength(1));
    act(() => liveFollow()!.emit("start", { library_dir: "/music", total: 1, cached_count: 1, force: false }));
    act(() => liveFollow()!.emit("album", makeAlbum({ id: "new", path: "/music/artist - a", _status: "fresh" })));
    expect(hook.result.current.albums.map((a) => a.id).sort()).toEqual(["new", "old"]);
    act(() =>
      liveFollow()!.emit("adopted", {
        old_id: "old",
        id: "new",
        old_path: "/music/Artist - A",
        path: "/music/artist - a",
      }),
    );
    act(() => liveFollow()!.emit("done", { count: 1, marked_missing_count: 0, scanned_at: 2 }));
    await waitFor(() => expect(hook.result.current.scan.status).toBe("done"));
    expect(hook.result.current.albums.map((a) => a.id)).toEqual(["new"]);
    expect(hook.result.current.scan.markedMissingCount).toBe(0);
  });
});

describe("useScanStream: a change made during a scan", () => {
  it("shows an album changed mid-scan at once, keeps streamed rows the database lacks", async () => {
    server.albums = [
      makeAlbum({ id: "a", has_embedded_cover: false, dir_mtime: 1 }),
      makeAlbum({ id: "b", has_embedded_cover: false, dir_mtime: 1 }),
    ];
    const { qc, hook } = setup();
    await reading();
    await tick();
    await waitFor(() => expect(hook.result.current.albums).toHaveLength(2));
    act(() => liveFollow()!.emit("start", { library_dir: "/music", total: 3, cached_count: 2, force: false }));
    act(() => liveFollow()!.emit("album", makeAlbum({ id: "new", _status: "fresh" })));
    await new Promise((r) => setTimeout(r, 10));

    // A cover is uploaded for "a" while the scan runs: the database row changes
    // and the bus invalidates the snapshot.
    server.albums = [makeAlbum({ id: "a", has_embedded_cover: true, dir_mtime: 99 }), server.albums[1]];
    await act(async () => {
      await qc.invalidateQueries({ queryKey: ["albums-snapshot"] });
    });

    await waitFor(() => {
      const a = hook.result.current.albums.find((x) => x.id === "a");
      expect(a?.has_embedded_cover).toBe(true);
      expect(a?.dir_mtime).toBe(99);
    });
    // The scan has not ended, and its unsaved row is still shown.
    expect(hook.result.current.scan.status).toBe("scanning");
    expect(hook.result.current.albums.map((a) => a.id)).toContain("new");
  });

  it("does not let an older snapshot row replace one the scan streamed later", async () => {
    const { qc, hook } = setup();
    await reading();
    await tick();
    await waitFor(() => expect(hook.result.current.albums).toHaveLength(1));
    act(() => liveFollow()!.emit("start", { library_dir: "/music", total: 1, cached_count: 0, force: false }));
    await act(async () => {
      await qc.invalidateQueries({ queryKey: ["albums-snapshot"] });
    });
    await new Promise((r) => setTimeout(r, 10));
    act(() => liveFollow()!.emit("album", makeAlbum({ id: "a", dir_mtime: 50, _status: "fresh" })));
    await new Promise((r) => setTimeout(r, 10));
    expect(hook.result.current.albums[0].dir_mtime).toBe(50);
  });
});

/**
 * A scan that ends without saving (cancelled, or aborted by the backend's
 * sanity check) is not reported as a finished scan: no "done" status, no
 * "Library up to date" message; the list goes back to what the database
 * holds (albums the stream showed but never stored drop out), and a toast
 * says what happened.
 */
describe("useScanStream: scans that end without saving", () => {
  it("cancel: requests it, shows cancelling, then reloads from the cache", async () => {
    const { hook } = setup();
    await reading();
    await tick();
    await waitFor(() => expect(hook.result.current.scan.canCancel).toBe(true));
    act(() => liveFollow()!.emit("start", { library_dir: "/music", total: 3, cached_count: 1, force: false }));
    act(() => liveFollow()!.emit("album", makeAlbum({ id: "unsaved" })));
    expect(hook.result.current.albums.map((a) => a.id)).toContain("unsaved");

    await act(async () => {
      await hook.result.current.cancel();
    });
    expect(server.requests.filter((r) => r === "POST /api/scan/cancel")).toHaveLength(1);
    expect(hook.result.current.scan.status).toBe("cancelling");

    act(() => liveFollow()!.emit("cancelling", { scanned: 1, total: 3 }));
    act(() =>
      liveFollow()!.emit("cancelled", {
        reason: "cancelled",
        phase: "albums",
        scanned: 1,
        total: 3,
        detail: "Scan cancelled after 1 of 3 album(s). Nothing was saved.",
      }),
    );
    expect(liveFollow()).toBeUndefined();
    await waitFor(() => expect(hook.result.current.albums.map((a) => a.id)).toEqual(["a"]));
    const scan = hook.result.current.scan;
    expect(scan.status).toBe("cancelled");
    expect(scan.canCancel).toBe(false);
    expect(scan.message).toContain("Nothing was saved");
    // Said once, by the status region, not by a toast as well.
    expect(toast).not.toHaveBeenCalled();
  });

  it("failed: reloads from the cache, and goes on following the bus, also after a remount", async () => {
    const { qc, hook } = setup();
    await reading();
    await tick();
    emit("start", { library_dir: "/music", total: 3, cached_count: 1, force: false });
    emit("album", makeAlbum({ id: "unsaved" }));
    expect(hook.result.current.albums.map((a) => a.id)).toContain("unsaved");
    emit("error", { detail: "disk I/O error" });
    await waitFor(() => expect(hook.result.current.albums.map((a) => a.id)).toEqual(["a"]));
    expect(hook.result.current.scan.status).toBe("error");

    const changed = async (list: { current: { albums: { id: string }[] } }, id: string) => {
      server.albums = [makeAlbum({ id })];
      await tick();
      await act(() => qc.invalidateQueries({ queryKey: ["albums-snapshot"] }));
      await waitFor(() => expect(list.current.albums.map((a) => a.id)).toEqual([id]));
    };
    await changed(hook.result, "b");
    hook.unmount();
    const again = mount(qc);
    await waitFor(() => expect(again.result.current.loaded).toBe(true));
    await changed(again.result, "c");
  });

  it("a cancel that comes too late leaves the scan to finish", async () => {
    server.cancelOutcome = "too_late";
    const { hook } = setup();
    await waitFor(() => expect(hook.result.current.scan.canCancel).toBe(true));
    act(() => liveFollow()!.emit("start", { library_dir: "/music", total: 1, cached_count: 1, force: false }));
    await act(async () => {
      await hook.result.current.cancel();
    });
    expect(hook.result.current.scan.status).toBe("scanning");
    act(() => liveFollow()!.emit("done", { count: 1, scanned_at: 2 }));
    await waitFor(() => expect(hook.result.current.scan.status).toBe("done"));
  });

  it("aborted: keeps the backend's reason and does not report done", async () => {
    const { hook } = setup();
    await reading();
    await tick();
    act(() => liveFollow()!.emit("start", { library_dir: "/music", total: 1, cached_count: 12, force: false }));
    act(() => liveFollow()!.emit("album", makeAlbum({ id: "unsaved" })));
    act(() =>
      liveFollow()!.emit("aborted", {
        reason: "vanish_ratio_exceeded",
        detail: "Scan aborted: 11 of 12 cached album(s) appear to be missing from disk.",
        vanish_count: 11,
        cached_count: 12,
      }),
    );
    await waitFor(() => expect(hook.result.current.albums.map((a) => a.id)).toEqual(["a"]));
    expect(hook.result.current.scan.status).toBe("aborted");
    expect(hook.result.current.scan.message).toContain("missing from disk");
    expect(toast.warning).not.toHaveBeenCalled();
    expect(toast).not.toHaveBeenCalled();
  });
});
