/**
 * Pins the event → cache-invalidation contract documented at the top of
 * useLibraryEventsStream.ts. This is the load-bearing reason the harness
 * exists: the mapping compiles regardless of what it does, so only a
 * behavioural test catches a regression when React Query / the bus
 * taxonomy shifts under a major dependency bump.
 */
import { describe, it, expect, vi } from "vitest";
import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { useLibraryEventsStream } from "@/hooks/useLibraryEventsStream";
import { DELEGATED_WORK_QUERY_KEY } from "@/hooks/useDelegatedWork";
import { clearPass, renamedTo, skippedRows, skipRow } from "@/lib/reviewPass";
import { RESEARCH_BATCHES_QUERY_KEY } from "@/hooks/useResearchBatches";
import { MockEventSource } from "@/test/setup";
import { clearSelection, selectAll, selectedAlbums } from "@/lib/reviewSelection";
import { subscribeEditionStale, type EditionSignal } from "@/lib/editionStale";

function setup() {
  const qc = new QueryClient();
  const invalidate = vi
    .spyOn(qc, "invalidateQueries")
    .mockResolvedValue(undefined);
  const remove = vi.spyOn(qc, "removeQueries").mockReturnValue(undefined);

  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  );
  const { unmount } = renderHook(() => useLibraryEventsStream(), { wrapper });

  const es = MockEventSource.last;
  if (!es) throw new Error("hook did not construct an EventSource");
  return { qc, invalidate, remove, es, unmount };
}

/** queryKeys passed to a spied invalidate/removeQueries call. */
const allKeysOf = (spy: { mock: { calls: unknown[][] } }) =>
  spy.mock.calls.map((c) => (c[0] as { queryKey: unknown[] }).queryKey);
/** Without the Review snapshot, what the scans found and research after scans,
 *  which have their own cases below. */
const keysOf = (spy: { mock: { calls: unknown[][] } }) =>
  allKeysOf(spy).filter(
    (k) =>
      k[0] !== "review" &&
      k[0] !== "research-after-scan" &&
      !String(k[0]).startsWith("scan-") &&
      !String(k[0]).startsWith("automation") &&
      !String(k[0]).startsWith("cover"),
  );
const coverKeysOf = (spy: { mock: { calls: unknown[][] } }) =>
  [...new Set(allKeysOf(spy).map((k) => String(k[0])).filter((k) => k.startsWith("cover")))].sort();
const automationKeysOf = (spy: { mock: { calls: unknown[][] } }) =>
  [...new Set(allKeysOf(spy).map((k) => String(k[0])).filter((k) => k.startsWith("automation")))].sort();
const scanKeysOf = (spy: { mock: { calls: unknown[][] } }) =>
  allKeysOf(spy)
    .map((k) => String(k[0]))
    .filter((k) => k.startsWith("scan-"))
    .sort();

describe("useLibraryEventsStream", () => {
  it("subscribes to the library-events SSE channel on mount", () => {
    const { es } = setup();
    expect(es.url).toBe("/api/library-events/stream");
  });

  it("AlbumTagsChanged invalidates snapshot + that album's tracks & resolution", () => {
    const { invalidate, es } = setup();
    es.emit("AlbumTagsChanged", { album_id: "a1" });
    expect(keysOf(invalidate)).toEqual([
      ["agent", "changes"],
      ["albums-snapshot"],
      ["tracks", "a1"],
      ["album-resolution", "a1"],
    ]);
  });

  it("no event touches a lookup's answer, so none can start one", () => {
    const { invalidate, remove, es } = setup();
    for (const name of ["AlbumTagsChanged", "AlbumMbAnchorSet", "TrackFingerprinted", "AlbumDeleted"]) {
      es.emit(name, { album_id: "a1" });
    }
    es.emit("AlbumRenamed", { old_album_id: "a1", new_album_id: "a2" });
    es.emit("LibraryScanCompleted", { album_count: 1 });
    es.emit("BulkBatchCompleted", {});
    es.emit("open", {});
    const keys = [...keysOf(invalidate), ...keysOf(remove)];
    expect(keys.length).toBeGreaterThan(0);
    expect(keys.filter((k) => k[0] === "album-lookup")).toEqual([]);
  });

  it("AlbumCoverChanged invalidates the snapshot and the assistant changes", () => {
    const { invalidate, es } = setup();
    es.emit("AlbumCoverChanged", { album_id: "a1" });
    expect(keysOf(invalidate)).toEqual([["agent", "changes"], ["albums-snapshot"]]);
  });

  it("AlbumSaveChanged refreshes the album saves and nothing else", () => {
    const { invalidate, es } = setup();
    es.emit("AlbumSaveChanged", { album_id: "a1", save_id: "s_1" });
    expect(allKeysOf(invalidate)).toEqual([["album-saves"]]);
  });

  it("what only the check sweep acts on refreshes nothing", () => {
    const { invalidate, remove, es } = setup();
    es.emit("AlbumMatchRefreshed", { album_id: "a1" });
    // `AgentStateChanged` of `work` comes with this one, and refreshes.
    es.emit("CoverAttemptsChanged", { ids: ["w1"] });
    expect([...allKeysOf(invalidate), ...allKeysOf(remove)]).toEqual([]);
  });

  it("AlbumBatchChanged refreshes the batches and nothing else", () => {
    const { invalidate, es } = setup();
    es.emit("AlbumBatchChanged", { batch_id: "b1" });
    expect(allKeysOf(invalidate)).toEqual([["album-batches"]]);
  });

  it("every (re)connect asks for the batches again", () => {
    const { invalidate, es } = setup();
    es.emit("open", {});
    expect(keysOf(invalidate)).toContainEqual(["album-batches"]);
  });

  it("every (re)connect asks for the album saves again", () => {
    const { invalidate, es } = setup();
    es.emit("open", {});
    expect(keysOf(invalidate)).toContainEqual(["album-saves"]);
  });

  it("AlbumMbAnchorSet invalidates snapshot + that album's resolution", () => {
    const { invalidate, es } = setup();
    es.emit("AlbumMbAnchorSet", { album_id: "a1" });
    expect(keysOf(invalidate)).toEqual([
      ["albums-snapshot"],
      ["album-resolution", "a1"],
    ]);
  });

  it("dir rename (old != new) drops old caches and invalidates new", () => {
    const { invalidate, remove, es } = setup();
    es.emit("AlbumRenamed", { old_album_id: "old", new_album_id: "new" });
    // Old id is gone forever (id = sha1(path)) → removeQueries.
    expect(keysOf(remove)).toEqual([
      ["tracks", "old"],
      ["album-resolution", "old"],
    ]);
    expect(keysOf(invalidate)).toEqual([
      ["agent", "changes"],
      ["albums-snapshot"],
      ["tracks", "new"],
      ["album-resolution", "new"],
    ]);
  });

  it("file-only rename (old == new) invalidates without removing", () => {
    const { invalidate, remove, es } = setup();
    es.emit("AlbumRenamed", { old_album_id: "same", new_album_id: "same" });
    expect(remove).not.toHaveBeenCalled();
    expect(keysOf(invalidate)).toEqual([
      ["agent", "changes"],
      ["albums-snapshot"],
      ["tracks", "same"],
      ["album-resolution", "same"],
    ]);
  });

  it("AlbumDeleted invalidates snapshot and drops the album's caches", () => {
    const { invalidate, remove, es } = setup();
    es.emit("AlbumDeleted", { album_id: "gone" });
    expect(keysOf(invalidate)).toEqual([["albums-snapshot"]]);
    expect(keysOf(remove)).toEqual([
      ["tracks", "gone"],
      ["album-resolution", "gone"],
    ]);
  });

  it("AlbumMarkedMissing invalidates the snapshot and the assistant changes and preserves cached track/resolution data", () => {
    const { invalidate, remove, es } = setup();
    es.emit("AlbumMarkedMissing", { album_id: "m1" });
    expect(keysOf(invalidate)).toEqual([["agent", "changes"], ["albums-snapshot"]]);
    // Contract: keep cached data so the DetailSheet can still render a
    // Missing album's known metadata.
    expect(remove).not.toHaveBeenCalled();
  });

  it("LibraryScanCompleted does a broad prefix-matched refresh", () => {
    const { invalidate, es } = setup();
    es.emit("LibraryScanCompleted", { album_count: 42 });
    expect(keysOf(invalidate)).toEqual([
      ["agent", "changes"],
      ["albums-snapshot"],
      ["tracks"],
      ["album-resolution"],
    ]);
  });

  it("LibraryScanStopped refreshes only the snapshot (the scan saved nothing)", () => {
    const { invalidate, es } = setup();
    es.emit("LibraryScanStopped", { reason: "cancelled", album_count: 3 });
    expect(keysOf(invalidate)).toEqual([["albums-snapshot"]]);
  });

  it("BulkBatchCompleted does a broad prefix-matched refresh", () => {
    const { invalidate, es } = setup();
    es.emit("BulkBatchCompleted");
    expect(keysOf(invalidate)).toEqual([
      ["agent", "changes"],
      ["albums-snapshot"],
      ["tracks"],
      ["album-resolution"],
    ]);
  });

  it("ChecksRerunFinished invalidates findings, checks and check details, reusing an in-flight refetch", () => {
    const { invalidate, es } = setup();
    es.emit("ChecksRerunFinished", {
      checks: ["track-gaps"],
      failed: [],
      album_ids: ["a1"],
    });
    expect(keysOf(invalidate)).toEqual([["findings"], ["checks"], ["check"]]);
    for (const call of invalidate.mock.calls) {
      const key = String((call[0] as { queryKey: unknown[] }).queryKey[0]);
      if (key === "review" || key.startsWith("scan-")) continue;
      expect(call[1]).toEqual({ cancelRefetch: false });
    }
  });

  it("ChecksRerunFinished leaves the album caches alone", () => {
    const { invalidate, remove, es } = setup();
    es.emit("ChecksRerunFinished", { checks: [], failed: [], album_ids: [] });
    expect(keysOf(invalidate)).not.toContainEqual(["albums-snapshot"]);
    expect(remove).not.toHaveBeenCalled();
  });

  it("re-invalidates every bus cache on (re)connect via the open event", () => {
    const { invalidate, es } = setup();
    es.emit("open");
    expect(keysOf(invalidate)).toEqual([
      ["research"],
      ["albums-snapshot"],
      ["tracks"],
      ["album-resolution"],
      ["agent"],
      ["album-saves"],
      ["album-batches"],
    ]);
  });

  it("refreshes research and the jobs cache when submitted work changes", () => {
    const { invalidate, es } = setup();
    es.emit("AgentStateChanged", { what: "work", ids: ["item"] });
    expect(keysOf(invalidate)).toEqual([["research"], ["jobs"], ["agent", "diagnostics"]]);
  });

  it("AgentStateChanged invalidates only the named agent family", () => {
    const { invalidate, remove, es } = setup();
    es.emit("AgentStateChanged", { what: "approvals", ids: ["x"] });
    es.emit("AgentStateChanged", { what: "pairings", ids: [] });
    es.emit("AgentStateChanged", { what: "activity", ids: ["p1"] });
    es.emit("AgentStateChanged", { what: "changes", ids: ["p1"] });
    expect(keysOf(invalidate)).toEqual([
      ["agent", "approvals"],
      ["agent", "pairings"],
      // A new pairing's facts are shown before its host connects.
      ["agent", "diagnostics"],
      // Who may take work, and what waits for whom (spec 017).
      ["research", "work"],
      ["agent", "research-readiness"],
      ["research", "batches"],
      ["agent", "activity"],
      ["agent", "changes"],
    ]);
    expect(remove).not.toHaveBeenCalled();
  });

  it("AgentStateChanged with an unknown family refreshes every agent cache", () => {
    const { invalidate, es } = setup();
    es.emit("AgentStateChanged", { what: "other", ids: [] });
    expect(keysOf(invalidate)).toEqual([["agent"]]);
  });

  it.each(["pairings", "hosts"])(
    "AgentStateChanged %s refreshes who is ready, the work and the batches, and no more",
    (what) => {
      const { invalidate, es } = setup();
      es.emit("AgentStateChanged", { what, ids: ["p1"] });
      const keys = keysOf(invalidate);
      for (const key of [["agent", "research-readiness"], ["research", "work"], ["research", "batches"]]) {
        expect(keys).toContainEqual(key);
      }
      expect(keys.filter((k) => k[0] === "review" || k[0] === "research-preview")).toEqual([]);
    },
  );

  it("AgentStateChanged hosts refreshes the diagnostics and the delegated-work list", () => {
    const { invalidate, es } = setup();
    es.emit("AgentStateChanged", { what: "hosts", ids: ["p1"] });
    // "Waiting for an assistant" depends on whether anyone is listening.
    expect(keysOf(invalidate)).toEqual([
      ["agent", "diagnostics"],
      ["research", "work"],
      ["agent", "research-readiness"],
      ["research", "batches"],
    ]);
  });

  it("AgentStateChanged work refreshes research (the delegated-work list) and the diagnostics", () => {
    const { invalidate, es } = setup();
    es.emit("AgentStateChanged", { what: "work", ids: ["w1"] });
    expect(keysOf(invalidate)).toEqual([["research"], ["jobs"], ["agent", "diagnostics"]]);
    // The delegated-work list sits under the key that is invalidated.
    expect(DELEGATED_WORK_QUERY_KEY.slice(0, 1)).toEqual(["research"]);
  });

  it("a research cancel (one request, a card or a batch) needs nothing beyond the work family", () => {
    const { invalidate, es } = setup();
    // Cancel publishes AgentStateChanged(work) after its commit; that one
    // event refreshes the delegated-work list, the batches and the job
    // cards, so no cancel handler invalidates anything itself.
    es.emit("AgentStateChanged", { what: "work", ids: ["w1", "w2"] });
    const keys = keysOf(invalidate);
    expect(keys).toEqual([["research"], ["jobs"], ["agent", "diagnostics"]]);
    expect(RESEARCH_BATCHES_QUERY_KEY.slice(0, 1)).toEqual(["research"]);
    // Nothing new: no provider list, no queue settings.
    expect(keys).not.toContainEqual(["ai-providers"]);
    expect(keys).not.toContainEqual(["settings"]);
  });

  it("SettingsChanged refreshes the settings and the UI preferences", () => {
    const { invalidate, es } = setup();
    es.emit("SettingsChanged", { keys: ["ui_theme"] });
    expect(keysOf(invalidate)).toEqual([["settings"], ["ui-prefs"]]);
  });

  it("ignores a payload with no album_id (guards against a relay shape change)", () => {
    const { invalidate, es } = setup();
    es.emit("AlbumTagsChanged", {});
    expect(invalidate).not.toHaveBeenCalled();
  });

  it("ignores a malformed (non-JSON) payload without throwing", () => {
    const { invalidate, es } = setup();
    expect(() => es.emit("AlbumTagsChanged", "}{ not json")).not.toThrow();
    expect(invalidate).not.toHaveBeenCalled();
  });

  it("closes the EventSource on unmount", () => {
    const { es, unmount } = setup();
    expect(es.closed).toBe(false);
    unmount();
    expect(es.closed).toBe(true);
  });
});

describe("the Review snapshot", () => {
  const changes: [string, unknown?][] = [
    ["ChecksRerunFinished", { checks: [], failed: [], album_ids: [] }],
    ["AgentStateChanged", { what: "work", ids: [] }],
    ["AgentStateChanged", { what: "approvals", ids: [] }],
    ["AgentStateChanged", { what: "something-new", ids: [] }],
    ["AlbumRenamed", { old_album_id: "a", new_album_id: "b" }],
    ["AlbumDeleted", { album_id: "a" }],
    ["AlbumMarkedMissing", { album_id: "a" }],
    ["AlbumTagsChanged", { album_id: "a" }],
    ["LibraryScanCompleted", { album_count: 1 }],
    ["BulkBatchCompleted", {}],
    ["SettingsChanged", { keys: ["library_dir"] }],
    ["open", {}],
  ];
  const reviewCalls = (invalidate: ReturnType<typeof setup>["invalidate"]) =>
    invalidate.mock.calls.filter((c) => (c[0] as { queryKey: unknown[] }).queryKey[0] === "review");

  it.each(changes)("is refreshed by %s %j", (name, data) => {
    const { invalidate, es } = setup();
    es.emit(name, data);
    expect(reviewCalls(invalidate)).toHaveLength(1);
    expect(reviewCalls(invalidate)[0][1]).toBeUndefined();
  });

  it("is not refreshed by events whose findings follow with ChecksRerunFinished", () => {
    const { invalidate, es } = setup();
    es.emit("TrackFingerprinted", { album_id: "a" });
    es.emit("AlbumCoverChanged", { album_id: "a" });
    es.emit("AlbumMbAnchorSet", { album_id: "a" });
    es.emit("AgentStateChanged", { what: "activity", ids: [] });
    es.emit("AgentStateChanged", { what: "hosts", ids: [] });
    expect(reviewCalls(invalidate)).toHaveLength(0);
  });

  // Many events can arrive during one read. Cancelling it for each would
  // keep the server working for answers nobody takes, and show none of them.
  it("lets a running read finish, then reads once more for the events that arrived", async () => {
    const qc = new QueryClient();
    const answers: ((v: number) => void)[] = [];
    const queryFn = vi.fn(() => new Promise<number>((done) => answers.push(done)));
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={qc}>{children}</QueryClientProvider>
    );
    const view = renderHook(
      () => {
        useLibraryEventsStream();
        return useQuery({ queryKey: ["review"], queryFn, staleTime: Infinity });
      },
      { wrapper },
    );
    await act(async () => answers[0](1));
    const es = MockEventSource.last!;
    act(() => es.emit("ChecksRerunFinished", {}));
    act(() => es.emit("AlbumDeleted", { album_id: "a" }));
    act(() => es.emit("ChecksRerunFinished", {}));
    expect(queryFn).toHaveBeenCalledTimes(2);

    await act(async () => answers[1](2));
    await waitFor(() => expect(queryFn).toHaveBeenCalledTimes(3));
    expect(view.result.current.data).toBe(2);
    await act(async () => answers[2](3));
    await waitFor(() => expect(view.result.current.data).toBe(3));
    expect(queryFn).toHaveBeenCalledTimes(3);
  });
});

describe("a pass through Review", () => {
  it("is told of a rename, so that a row follows its album", () => {
    const qc = new QueryClient();
    renderHook(() => useLibraryEventsStream(), {
      wrapper: ({ children }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>,
    });
    skipRow("old");
    act(() => MockEventSource.instances.at(-1)!.emit("AlbumRenamed", { old_album_id: "old", new_album_id: "new" }));
    expect([...skippedRows()]).toEqual(["new"]);
    expect(renamedTo("old")).toBe("new");
    clearPass();
  });
});

describe("useLibraryEventsStream and an open comparison of editions", () => {
  it("passes each event on, and refetches neither of its queries", () => {
    const { invalidate, remove, es } = setup();
    const got: EditionSignal[] = [];
    const stop = subscribeEditionStale("a1", (s) => got.push(s));
    for (const name of ["AlbumTagsChanged", "AlbumCoverChanged", "AlbumMbAnchorSet", "AlbumMarkedMissing", "AlbumDeleted"]) {
      es.emit(name, { album_id: "a1" });
      es.emit(name, { album_id: "a2" });
    }
    expect(got).toEqual(Array(5).fill({ kind: "stale" }));
    got.length = 0;
    for (const name of ["LibraryScanCompleted", "BulkBatchCompleted", "SettingsChanged", "open"]) es.emit(name, {});
    expect(got).toEqual(Array(4).fill({ kind: "check" }));
    got.length = 0;
    es.emit("AlbumRenamed", { old_album_id: "a1", new_album_id: "b1" });
    expect(got).toEqual([{ kind: "renamed", albumId: "b1" }]);
    const keys = [...allKeysOf(invalidate), ...allKeysOf(remove)].map((k) => String(k[0]));
    expect(keys.filter((k) => k.startsWith("album-editions"))).toEqual([]);
    expect(MockEventSource.instances).toHaveLength(1);
    stop();
  });
});

describe("research all (spec 015)", () => {
  it("carries a rename to the selection", () => {
    const { es } = setup();
    selectAll(["a1", "b"]);
    es.emit("AlbumRenamed", { old_album_id: "a1", new_album_id: "a2" });
    expect([...selectedAlbums()].sort()).toEqual(["a2", "b"]);
    clearSelection();
  });

  it("no event touches an open preview, and there is one stream", () => {
    const { invalidate, remove, es } = setup();
    for (const name of ["AlbumTagsChanged", "AlbumMbAnchorSet", "AlbumDeleted", "AlbumMarkedMissing"]) {
      es.emit(name, { album_id: "a1" });
    }
    es.emit("AgentStateChanged", { what: "work" });
    es.emit("AgentStateChanged", { what: "pairings" });
    es.emit("LibraryScanCompleted", {});
    es.emit("BulkBatchCompleted", {});
    es.emit("open", {});
    const keys = [...keysOf(invalidate), ...keysOf(remove)];
    expect(keys.filter((k) => k[0] === "research-preview")).toEqual([]);
    expect(MockEventSource.instances).toHaveLength(1);
  });
});

describe("a batch's steady stream of events", () => {
  it("lets the read running finish, and follows it with one more", async () => {
    const qc = new QueryClient();
    const answers: ((v: number) => void)[] = [];
    const reads: AbortSignal[] = [];
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={qc}>{children}</QueryClientProvider>
    );
    const { result } = renderHook(
      () => {
        useLibraryEventsStream();
        return useQuery({
          queryKey: ["album-batches", "list"],
          queryFn: ({ signal }) => {
            reads.push(signal);
            return new Promise<number>((r) => answers.push(r));
          },
          staleTime: Infinity,
        });
      },
      { wrapper },
    );
    const es = MockEventSource.last!;
    for (let i = 0; i < 5; i++) es.emit("AlbumBatchChanged", { batch_id: "b1" });
    expect(reads).toHaveLength(1);
    expect(reads[0]!.aborted).toBe(false);
    await act(async () => answers[0]!(1));
    await waitFor(() => expect(reads).toHaveLength(2));
    await act(async () => answers[1]!(2));
    await waitFor(() => expect(result.current.data).toBe(2));
    expect(reads).toHaveLength(2);
  });
});

describe("a batch's saves, one after another", () => {
  // A read that cannot be aborted goes on when it is cancelled, so cancelling
  // for every event would leave requests to pile up until the browser refuses.
  it.each([
    ["AlbumMbAnchorSet", ["albums-snapshot"]],
    ["AlbumSaveChanged", ["album-saves"]],
    ["AlbumCoverChanged", ["albums-snapshot"]],
  ])("starts no second read of %s's list while one runs", async (name, key) => {
    const qc = new QueryClient();
    const answers: ((v: number) => void)[] = [];
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={qc}>{children}</QueryClientProvider>
    );
    renderHook(
      () => {
        useLibraryEventsStream();
        return useQuery({
          queryKey: key,
          queryFn: () => new Promise<number>((r) => answers.push(r)),
          staleTime: Infinity,
        });
      },
      { wrapper },
    );
    await act(async () => answers[0]!(0));
    const es = MockEventSource.last!;
    for (let i = 0; i < 20; i++) es.emit(name, { album_id: `a${i}`, save_id: "s" });
    expect(answers).toHaveLength(2);
    await act(async () => answers[1]!(1));
    await waitFor(() => expect(answers).toHaveLength(3));
  });
});

describe("what the scans found", () => {
  const all = ["scan-record-albums", "scan-records", "scan-summary"];

  it.each<[string, object, string[]]>([
    ["LibraryScanCompleted", { album_count: 1, scan_id: "s1" }, all],
    ["SettingsChanged", { keys: ["library_dir"] }, all],
    ["AgentStateChanged", { what: "work" }, all],
    ["BulkBatchCompleted", {}, all],
    ["open", {}, all],
    ["AlbumRenamed", { old_album_id: "a1", new_album_id: "a2" }, ["scan-record-albums", "scan-summary"]],
    ["AlbumDeleted", { album_id: "a1" }, ["scan-record-albums", "scan-summary"]],
    ["AlbumMarkedMissing", { album_id: "a1" }, ["scan-summary"]],
    ["ChecksRerunFinished", {}, ["scan-summary"]],
    ["TrackFingerprinted", { album_id: "a1" }, []],
    ["AlbumTagsChanged", { album_id: "a1" }, []],
    ["LibraryScanStopped", { reason: "cancelled" }, []],
  ])("%s refreshes %o", (name, data, want) => {
    const { invalidate, es } = setup();
    es.emit(name, data);
    expect(scanKeysOf(invalidate)).toEqual(want);
  });

  it("after a reconnect the summary is the one committed meanwhile, and an older answer is not shown", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const answers: ((v: string) => void)[] = [];
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={qc}>{children}</QueryClientProvider>
    );
    const { result } = renderHook(
      () => {
        useLibraryEventsStream();
        return useQuery({
          queryKey: ["scan-summary"],
          queryFn: () => new Promise<string>((r) => answers.push(r)),
          staleTime: Infinity,
        });
      },
      { wrapper },
    );
    await waitFor(() => expect(answers).toHaveLength(1));
    await act(async () => answers[0]("at first"));
    // A read is on its way when the stream breaks; the scan commits meanwhile.
    act(() => void qc.invalidateQueries({ queryKey: ["scan-summary"] }));
    await waitFor(() => expect(answers).toHaveLength(2));
    act(() => MockEventSource.last!.emit("open", {}));
    await waitFor(() => expect(answers).toHaveLength(3));
    await act(async () => {
      answers[2]("after the commit");
      answers[1]("before the commit");
    });
    await waitFor(() => expect(result.current.data).toBe("after the commit"));
  });
});

describe("research after scans (spec 019)", () => {
  const AFTER = "research-after-scan";
  const refreshed = (invalidate: ReturnType<typeof setup>["invalidate"]) =>
    allKeysOf(invalidate).map((k) => String(k[0]));

  it("ScanResearchChanged refreshes the status and what the scans say", () => {
    const { invalidate, es } = setup();
    es.emit("ScanResearchChanged", { scan_id: "s1" });
    expect(refreshed(invalidate).sort()).toEqual([AFTER, "scan-record-albums", "scan-records", "scan-summary"]);
  });

  it("a setting, the assistants, a scan and a reconnect refresh the status too", () => {
    for (const [name, data] of [
      ["SettingsChanged", { keys: ["research_after_scan"] }],
      ["AgentStateChanged", { what: "pairings" }],
      ["LibraryScanCompleted", {}],
      ["open", {}],
    ] as const) {
      const { invalidate, es, unmount } = setup();
      es.emit(name, data);
      expect(refreshed(invalidate), name).toContain(AFTER);
      unmount();
    }
  });

  it.each(["AutomationChanged", "SettingsChanged", "LibraryScanCompleted", "BulkBatchCompleted", "open"])(
    "%s refreshes the rule's status and runs",
    (name) => {
      const { invalidate, es } = setup();
      es.emit(name, {});
      expect(automationKeysOf(invalidate)).toEqual(["automation", "automation-runs"]);
    },
  );

  it("AutomationChanged refreshes what the scans found", () => {
    const { invalidate, es } = setup();
    es.emit("AutomationChanged", { run_id: "r1" });
    expect(scanKeysOf(invalidate)).toEqual(["scan-record-albums", "scan-records", "scan-summary"]);
  });

  it("no event touches what is about to be approved or activated", () => {
    const { invalidate, remove, es } = setup();
    for (const name of ["AutomationChanged", "SettingsChanged", "AlbumMbAnchorSet", "open"]) {
      es.emit(name, { album_id: "a1" });
    }
    const keys = [...allKeysOf(invalidate), ...allKeysOf(remove)].map((k) => String(k[0]));
    expect(keys).not.toContain("automation-run-now");
    expect(keys).not.toContain("automation-preview");
  });

  it.each(["CoverRuleChanged", "SettingsChanged", "LibraryScanCompleted", "BulkBatchCompleted", "open"])(
    "%s refreshes the cover rule's status and runs",
    (name) => {
      const { invalidate, es } = setup();
      es.emit(name, {});
      expect(coverKeysOf(invalidate)).toEqual(["cover-rule", "cover-runs"]);
    },
  );

  it("a rename or a removal refreshes the cover runs", () => {
    for (const [name, data] of [
      ["AlbumRenamed", { old_album_id: "a1", new_album_id: "a2" }],
      ["AlbumDeleted", { album_id: "a1" }],
    ] as const) {
      const { invalidate, es, unmount } = setup();
      es.emit(name, data);
      expect(coverKeysOf(invalidate)).toEqual(["cover-runs"]);
      unmount();
    }
  });

  it("CoverRuleChanged refreshes what the scans found", () => {
    const { invalidate, es } = setup();
    es.emit("CoverRuleChanged", { run_id: "c1" });
    expect(scanKeysOf(invalidate)).toEqual(["scan-record-albums", "scan-records", "scan-summary"]);
  });

  it("no event touches the cover list or preview about to be agreed to", () => {
    const { invalidate, remove, es } = setup();
    for (const name of [
      "CoverRuleChanged",
      "SettingsChanged",
      "LibraryScanCompleted",
      "BulkBatchCompleted",
      "AlbumCoverChanged",
      "open",
    ]) {
      es.emit(name, { album_id: "a1" });
    }
    const keys = [...allKeysOf(invalidate), ...allKeysOf(remove)].map((k) => String(k[0]));
    expect(keys).not.toContain("cover-list");
    expect(keys).not.toContain("cover-rule-preview");
  });
});
