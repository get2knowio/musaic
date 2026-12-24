/** Which events make an open comparison untrustworthy (N27, N28). */
import { describe, expect, it, vi } from "vitest";

import { noteEditionEvent, subscribeEditionStale, type EditionSignal } from "@/lib/editionStale";

function watch(albumId: string) {
  const got: EditionSignal[] = [];
  const stop = subscribeEditionStale(albumId, (s) => got.push(s));
  return { got, stop };
}

const NAMED = [
  "AlbumTagsChanged",
  "AlbumCoverChanged",
  "AlbumMbAnchorSet",
  "AlbumMarkedMissing",
  "AlbumDeleted",
] as const;

describe("edition staleness", () => {
  it.each(NAMED)("%s naming the album marks it stale at once", (name) => {
    const w = watch("a1");
    noteEditionEvent({ name, albumId: "a1" });
    expect(w.got).toEqual([{ kind: "stale" }]);
    w.stop();
  });

  it.each(NAMED)("%s about another album says nothing", (name) => {
    const w = watch("a1");
    noteEditionEvent({ name, albumId: "a2" });
    expect(w.got).toEqual([]);
    w.stop();
  });

  it.each(["LibraryScanCompleted", "BulkBatchCompleted", "SettingsChanged", "open"] as const)(
    "%s names no album: check again",
    (name) => {
      const w = watch("a1");
      noteEditionEvent({ name });
      expect(w.got).toEqual([{ kind: "check" }]);
      w.stop();
    },
  );

  it("follows a rename to the new id", () => {
    const w = watch("a1");
    noteEditionEvent({ name: "AlbumRenamed", albumId: "a1", newId: "b1" });
    expect(w.got).toEqual([{ kind: "renamed", albumId: "b1" }]);
    noteEditionEvent({ name: "AlbumRenamed", albumId: "a1", newId: "a1" });
    expect(w.got.at(-1)).toEqual({ kind: "renamed", albumId: "a1" });
    w.stop();
  });

  it("an unsubscribed listener hears nothing", () => {
    const fn = vi.fn();
    subscribeEditionStale("a1", fn)();
    noteEditionEvent({ name: "open" });
    expect(fn).not.toHaveBeenCalled();
  });
});
