import { describe, expect, it } from "vitest";

import {
  batchOptions,
  countsText,
  nextAnnouncement,
  reasonWords,
  scopeWords,
  totalsText,
  type Heard,
} from "@/lib/albumBatch";
import { batchRun } from "@/test/batches";

describe("the words of a batch", () => {
  it("names the four numbers", () => {
    expect(totalsText({ albums: 3, changes: 4, music_files: 8, cover_files: 1, digest: "d" })).toBe(
      "4 changes on 3 albums, 8 music files, 1 cover file",
    );
    expect(totalsText({ albums: 1, changes: 1, music_files: 0, cover_files: 0, digest: "d" })).toBe(
      "1 change on 1 album, 0 music files, 0 cover files",
    );
  });

  it("names each scope", () => {
    expect(scopeWords({ kind: "all", filter: null, label: "All matching" })).toBe("All matching albums");
    expect(scopeWords({ kind: "category", filter: "check:no-cover-art", label: "No cover art" })).toBe(
      "Category “No cover art”",
    );
    expect(scopeWords({ kind: "page", filter: null, label: "On screen" })).toBe("Albums on screen");
    expect(scopeWords({ kind: "selection", filter: null, label: "Selected" })).toBe("Selected albums");
  });

  it("lists only the outcomes that happened, in one order", () => {
    expect(countsText({ skipped: 1, saved: 3, not_reached: 2 })).toBe("3 saved, 1 skipped, 2 not reached");
    expect(countsText({})).toBe("");
  });

  it("says why an album was skipped or not saved", () => {
    expect(reasonWords("changed")).toBe("changed since the preview");
    expect(reasonWords("offline")).toBe("Musaic is offline");
    expect(reasonWords("something_new")).toBe("something_new");
  });
});

describe("the scopes offered", () => {
  const input = {
    withheld: null,
    filter: { filter: "all_open", name: "All open", albums: 5 },
    onScreen: ["a", "b"],
    selected: ["a"],
    skipped: [] as string[],
  };

  it("offers each with what it covers, all matching first", () => {
    expect(batchOptions(input).map((o) => [o.key, o.name, o.request])).toEqual([
      ["all", "All matching albums", { scope: "all" }],
      ["category", "This category: All open (5 albums)", { scope: "category", filter: "all_open" }],
      ["page", "The 2 albums on screen", { scope: "page", album_ids: ["a", "b"] }],
      ["selection", "Selected albums (1)", { scope: "selection", album_ids: ["a"] }],
    ]);
  });

  it("leaves out all matching while withheld, and empty scopes", () => {
    const some = batchOptions({ ...input, withheld: "a scan is running", onScreen: [], selected: [] });
    expect(some.map((o) => o.key)).toEqual(["category"]);
    expect(batchOptions({ ...input, filter: null }).map((o) => o.key)).toEqual(["all", "page", "selection"]);
  });

  it("sends what was skipped for now with the category", () => {
    const category = batchOptions({ ...input, skipped: ["z"] }).find((o) => o.key === "category")!;
    expect(category.request).toEqual({ scope: "category", filter: "all_open", skipped: ["z"] });
  });
});

describe("announcements", () => {
  const running = (saved: number) => batchRun({ state: "running", member_count: 100, counts: { saved } });

  it("says the start and the end once, and in between at most every ten seconds", () => {
    let heard: Heard | null = null;
    const said: string[] = [];
    const hear = (run: ReturnType<typeof batchRun>, now: number) => {
      const next = nextAnnouncement(heard, run, now);
      heard = next.heard;
      if (next.say) said.push(next.say);
    };
    hear(running(0), 0);
    // One per album, a second apart, for half a minute.
    for (let s = 1; s <= 30; s++) hear(running(s), s * 1000);
    const end = batchRun({ state: "finished", member_count: 100, counts: { saved: 100 } });
    hear(end, 31_000);
    hear(end, 45_000);
    expect(said).toEqual([
      "Saving the batch: 100 albums.",
      "10 of 100 albums done.",
      "20 of 100 albums done.",
      "30 of 100 albums done.",
      "Batch finished: 100 saved.",
    ]);
  });

  it("says nothing between when the count stays, and nothing of a batch it never saw running", () => {
    const first = nextAnnouncement(null, running(1), 0);
    expect(nextAnnouncement(first.heard, running(1), 60_000).say).toBeNull();
    expect(nextAnnouncement(null, batchRun({ state: "finished" }), 0).say).toBeNull();
  });
});

describe("a view limited to a scan", () => {
  it("never offers all, and sends and names the scan with every other scope", () => {
    const options = batchOptions({
      withheld: null,
      filter: { filter: "all_open", name: "All open", albums: 2 },
      onScreen: ["a"],
      selected: ["a"],
      skipped: [],
      scan: { id: "s1", name: "New in the scan of 3 May" },
    });
    expect(options.map((o) => o.key)).toEqual(["category", "page", "selection"]);
    for (const o of options) {
      expect(o.request.scan).toBe("s1");
      expect(o.name).toContain("new in the scan of 3 May");
    }
  });
});
