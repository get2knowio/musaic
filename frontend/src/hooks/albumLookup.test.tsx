/**
 * The stored read and the explicit lookup (spec 009): nothing is looked up
 * until asked, one activation is one request, and the answer is shown only
 * while the album is still what the lookup saw.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";

import { useAlbumLookup, useStoredResolution } from "@/hooks/useAlbumResolution";
import { makeAlbum } from "@/test/fixtures";
import type { Album } from "@/lib/types";

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const answer = (mbid: string | null, extra: object = {}) => ({
  album_id: "a1",
  anchor: mbid ? { value: mbid, source: "musicbrainz", confidence: 1 } : null,
  tracks: [],
  unresolved_track_count: 0,
  notes: [],
  ...extra,
});

const ALBUM: Album = makeAlbum({ id: "a1", dir_mtime: 10, mb_release_group_mbid: null });

let calls: string[];
let release: ((r: Response) => void) | null;

beforeEach(() => {
  calls = [];
  release = null;
  vi.stubGlobal(
    "fetch",
    vi.fn((url: string) => {
      calls.push(String(url));
      if (String(url).endsWith("/resolution/stored")) return Promise.resolve(json(null));
      return new Promise<Response>((resolve) => {
        release = resolve;
      });
    }),
  );
});
afterEach(() => vi.unstubAllGlobals());

function setup(album: Album = ALBUM) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  );
  const hook = renderHook((a: Album) => useAlbumLookup(a), { wrapper, initialProps: album });
  return { qc, wrapper, ...hook };
}

const lookups = () => calls.filter((c) => !c.endsWith("/stored"));
const respond = async (r: Response) => {
  await act(async () => release!(r));
};

/** What the event stream does for this album, and on a reconnect. */
async function events(qc: QueryClient) {
  await act(async () => {
    await qc.invalidateQueries({ queryKey: ["album-resolution", "a1"] });
    await qc.invalidateQueries({ queryKey: ["albums-snapshot"] });
    await qc.invalidateQueries({ queryKey: ["tracks"] });
    await qc.invalidateQueries({ queryKey: ["album-resolution"] });
  });
}

describe("useStoredResolution", () => {
  it("reads only what is held", async () => {
    const { wrapper } = setup();
    const stored = renderHook(() => useStoredResolution("a1"), { wrapper });
    await waitFor(() => expect(stored.result.current.data).toBeNull());
    expect(calls).toEqual(["/api/albums/a1/resolution/stored"]);
  });
});

describe("useAlbumLookup", () => {
  it("asks nothing until told, and once per activation", async () => {
    const { result } = setup();
    expect(result.current.answer).toBeNull();
    expect(calls).toEqual([]);
    act(() => {
      result.current.lookup();
      result.current.lookup();
    });
    await waitFor(() => expect(result.current.isRunning).toBe(true));
    act(() => result.current.lookup());
    expect(lookups()).toEqual(["/api/albums/a1/resolution"]);
    await respond(json(answer("mb-1")));
    await waitFor(() => expect(result.current.answer?.anchor?.value).toBe("mb-1"));
    expect(result.current.isRunning).toBe(false);
  });

  it("sends force for matching by audio and reports an incomplete answer", async () => {
    const { result } = setup();
    act(() => result.current.lookup({ force: true }));
    await waitFor(() => expect(release).not.toBeNull());
    expect(lookups()).toEqual(["/api/albums/a1/resolution?force=true"]);
    await respond(json(answer(null, { incomplete: true })));
    await waitFor(() => expect(result.current.answer?.incomplete).toBe(true));
    expect(result.current.forced).toBe(true);
  });

  it("keeps the server's reason for a refusal", async () => {
    const { result } = setup();
    act(() => result.current.lookup());
    await waitFor(() => expect(release).not.toBeNull());
    await respond(json({ detail: "A restore is running" }, 409));
    await waitFor(() => expect(result.current.error?.message).toBe("A restore is running"));
    expect(result.current.answer).toBeNull();
  });

  it.each([
    ["the event first", true],
    ["the response first", false],
  ])("the lookup's own match keeps it (%s)", async (_name, eventFirst) => {
    const { result, rerender, qc } = setup();
    act(() => result.current.lookup());
    await waitFor(() => expect(release).not.toBeNull());
    const matched = { ...ALBUM, mb_release_group_mbid: "mb-1" };
    if (eventFirst) {
      rerender(matched);
      await events(qc);
    }
    await respond(json(answer("mb-1")));
    if (!eventFirst) {
      rerender(matched);
      await events(qc);
    }
    await waitFor(() => expect(result.current.answer?.anchor?.value).toBe("mb-1"));
    expect(lookups()).toHaveLength(1);
  });

  it.each<[string, Partial<Album>]>([
    ["a tag write or a cover change", { dir_mtime: 11 }],
    ["a rename", { path: "/music/elsewhere" }],
    ["going missing", { missing_since: "2026-01-01T00:00:00Z" }],
    ["another match", { mb_release_group_mbid: "mb-2" }],
  ])("%s withdraws it, in both orders", async (_name, change) => {
    const after = setup();
    act(() => after.result.current.lookup());
    await waitFor(() => expect(release).not.toBeNull());
    await respond(json(answer("mb-1")));
    await waitFor(() => expect(after.result.current.answer).not.toBeNull());
    after.rerender({ ...ALBUM, ...change });
    await events(after.qc);
    expect(after.result.current.answer).toBeNull();
    after.unmount();

    release = null;
    const before = setup();
    act(() => before.result.current.lookup());
    await waitFor(() => expect(release).not.toBeNull());
    before.rerender({ ...ALBUM, ...change });
    await events(before.qc);
    await respond(json(answer("mb-1")));
    expect(before.result.current.answer).toBeNull();
    expect(lookups()).toHaveLength(2);
  });

  it("a cleared match withdraws it", async () => {
    const matched = { ...ALBUM, mb_release_group_mbid: "mb-0" };
    const { result, rerender } = setup(matched);
    act(() => result.current.lookup());
    await waitFor(() => expect(release).not.toBeNull());
    await respond(json(answer("mb-0")));
    await waitFor(() => expect(result.current.answer).not.toBeNull());
    rerender({ ...matched, mb_release_group_mbid: null, mb_last_checked_at: null });
    // The one before the lookup was "mb-0", the one found too: no match is
    // neither.
    expect(result.current.answer).toBeNull();
  });

  it.each([
    ["while the panel is open", false],
    ["also when the match reached the album after the panel closed", true],
  ])("rejecting the match the lookup itself found withdraws it (%s)", async (_name, reopened) => {
    const first = setup();
    act(() => first.result.current.lookup());
    await waitFor(() => expect(release).not.toBeNull());
    await respond(json(answer("mb-1")));
    await waitFor(() => expect(first.result.current.answer).not.toBeNull());
    const matched: Album = { ...ALBUM, mb_release_group_mbid: "mb-1" };
    let hook: Pick<typeof first, "result" | "rerender"> = first;
    if (reopened) {
      first.unmount();
      hook = renderHook((a: Album) => useAlbumLookup(a), { wrapper: first.wrapper, initialProps: matched });
    } else {
      first.rerender(matched);
    }
    expect(hook.result.current.answer?.anchor?.value).toBe("mb-1");
    // "Wrong match?": the album is unmatched again, as it was before the lookup.
    hook.rerender({ ...ALBUM });
    expect(hook.result.current.answer).toBeNull();
    expect(lookups()).toHaveLength(1);
  });

  it("a scan that changes nothing and a reconnect keep it, past the panel closing", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const { result, unmount, qc, wrapper } = setup();
      act(() => result.current.lookup());
      await waitFor(() => expect(release).not.toBeNull());
      await respond(json(answer("mb-1")));
      await waitFor(() => expect(result.current.answer).not.toBeNull());
      unmount();
      await events(qc);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(60 * 60 * 1000);
      });
      const again = renderHook(() => useAlbumLookup({ ...ALBUM }), { wrapper });
      expect(again.result.current.answer?.anchor?.value).toBe("mb-1");
      expect(lookups()).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("never shows one album's answer on another", async () => {
    const { result, rerender } = setup();
    act(() => result.current.lookup());
    await waitFor(() => expect(release).not.toBeNull());
    rerender(makeAlbum({ id: "a2", dir_mtime: 10, mb_release_group_mbid: null }));
    expect(result.current.isRunning).toBe(false);
    await respond(json(answer("mb-1")));
    expect(result.current.answer).toBeNull();
    rerender(ALBUM);
    await waitFor(() => expect(result.current.answer?.anchor?.value).toBe("mb-1"));
  });
});
