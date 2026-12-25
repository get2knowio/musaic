/** The preview of a batch, its approval and its run (spec 016). Only Approve saves. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, screen, waitFor } from "@testing-library/react";

import {
  ALL,
  CATEGORY,
  announced,
  approve,
  box,
  dialog,
  json,
  listed,
  refusal,
  renderBatch,
  settle,
  shownTotals,
} from "@/test/batchHarness";
import { acceptance, batchDetail, member, result, totals } from "@/test/batches";
import { snapshot } from "@/test/reviewSnapshot";

// A closed preview is discarded a moment later: let that happen under this
// test's stubs, not the next one's.
afterEach(async () => {
  vi.useRealTimers();
  cleanup();
  await settle();
  vi.unstubAllGlobals();
});

const shown = () => screen.findByRole("list", { name: "Albums in this batch" });

describe("the preview", () => {
  it("lists the changes by album with the cover's image and the app's four totals", async () => {
    const h = renderBatch();
    await shown();
    expect(h.prepares().map((p) => p.body)).toEqual([{ scope: "all" }]);
    expect(dialog()).toHaveTextContent("Batch: All matching albums · 4 albums");
    expect(shownTotals()).toEqual({ Albums: "4", Changes: "5", "Music files": "16", "Cover files": "2" });
    expect(listed().getByRole("img", { name: "New cover for Tides" })).toHaveAttribute(
      "src",
      "/api/review/batches/b1/covers/ti",
    );
    expect(listed().getByRole("img", { name: "New cover for Tides" })).toHaveAttribute("loading", "lazy");
    for (const name of ["Tides: record the match", "Tides: add the cover", "Horizon: record the match"]) {
      expect(box(name)).toBeChecked();
    }
    expect(dialog()).toHaveTextContent("1 of these albums is not listed in Review.");
    expect(dialog()).toHaveTextContent("full-size covers are downloaded when you approve");
    expect(approve()).toHaveTextContent("Approve 5 changes");
    expect(h.approvals()).toHaveLength(0);
  });

  it("says what is left out and why, and where other editions were not looked up", async () => {
    renderBatch({
      options: [{ key: "selection", name: "Selected albums (2)", request: { scope: "selection", album_ids: ["a", "n"] } }],
      pages: [
        acceptance({
          scope: { kind: "selection", filter: null, label: "Selected" },
          members: [member("ho", "Horizon", ["match"], { editions_compared: false })],
          member_count: 1,
          totals: totals(1, 1, 0, 0),
          left_out: [{ album_id: "n", artist: "A", title: "Night Drive", reason: "nothing_eligible" }],
          left_out_more: 3,
        }),
      ],
    });
    await shown();
    expect(dialog()).toHaveTextContent("Batch: Selected albums · 1 album");
    expect(dialog()).toHaveTextContent("Night Drive — A: nothing to approve here");
    expect(dialog()).toHaveTextContent("and 3 more");
    expect(dialog()).toHaveTextContent("Other editions were not looked up");
    expect(dialog()).not.toHaveTextContent("full-size covers");
  });

  it("does not approve on Enter anywhere but on the Approve button", async () => {
    const h = renderBatch();
    await shown();
    expect(dialog()).toHaveFocus();
    for (const target of [dialog(), box("Include Tides"), screen.getByRole("combobox", { name: "Sort by" })]) {
      fireEvent.keyDown(target, { key: "Enter" });
      fireEvent.keyUp(target, { key: "Enter" });
    }
    await settle();
    expect(h.approvals()).toHaveLength(0);
    expect(dialog().querySelector("form")).toBeNull();
  });
});

describe("leaving albums out", () => {
  it("shows the app's totals for what is left, and holds Approve until they arrive", async () => {
    let answer!: (r: Response) => void;
    const h = renderBatch({ selects: [new Promise<Response>((r) => (answer = r))] });
    await shown();
    fireEvent.click(box("Include Sunday"));
    expect(box("Include Sunday")).not.toBeChecked();
    expect(box("Sunday: add the cover")).not.toBeChecked();
    expect(approve()).toBeDisabled();
    await settle();
    expect(h.selects().map((s) => s.body)).toEqual([{ exclude: ["su:cover"] }]);
    await act(async () => answer(json({ totals: totals(3, 4, 8, 1, "d2") })));
    await waitFor(() => expect(approve()).toBeEnabled());
    expect(shownTotals()).toEqual({ Albums: "3", Changes: "4", "Music files": "8", "Cover files": "1" });
    expect(announced()).toContain("4 changes on 3 albums, 8 music files, 1 cover file");
  });

  it("leaves out one change of an album, which is then partly ticked", async () => {
    const h = renderBatch();
    await shown();
    fireEvent.click(box("Tides: add the cover"));
    await settle();
    expect(h.selects()[0]!.body).toEqual({ exclude: ["ti:cover"] });
    expect(box("Include Tides")).toHaveProperty("indeterminate", true);
    fireEvent.click(box("Include Tides"));
    await settle();
    expect(h.selects()[1]!.body).toEqual({ include: ["ti:match", "ti:cover"] });
  });

  it("sends quick ticks in order and the last answer wins", async () => {
    const answers: ((r: Response) => void)[] = [];
    const later = () => new Promise<Response>((r) => answers.push(r));
    const h = renderBatch({ selects: [later(), later()] });
    await shown();
    fireEvent.click(box("Include Sunday"));
    fireEvent.click(box("Include Horizon"));
    await settle();
    expect(h.selects(), "one at a time").toHaveLength(1);
    await act(async () => answers[0]!(json({ totals: totals(3, 4, 8, 1, "d2") })));
    await settle();
    expect(approve()).toBeDisabled();
    await act(async () => answers[1]!(json({ totals: totals(2, 3, 8, 1, "d3") })));
    await waitFor(() => expect(approve()).toBeEnabled());
    expect(shownTotals().Changes).toBe("3");
    fireEvent.click(approve());
    await settle();
    expect(h.approvals()[0]!.body.totals_digest).toBe("d3");
  });

  it("cannot approve nothing, and says so", async () => {
    renderBatch({ selects: [totals(0, 0, 0, 0, "d0")] });
    await shown();
    fireEvent.click(box("Include Sunday"));
    await waitFor(() => expect(dialog()).toHaveTextContent("Nothing is selected."));
    expect(approve()).toBeDisabled();
  });

  it("keeps what was left out across sorting and pages", async () => {
    const page = acceptance({ member_count: 120 });
    const without = acceptance({
      member_count: 120,
      totals: totals(3, 4, 8, 1, "d2"),
      members: [{ ...page.members[2]!, changes: [{ ...page.members[2]!.changes[0]!, included: false }] }],
    });
    const h = renderBatch({ pages: [page], page: (offset, sort) => ({ ...without, offset, limit: 50, id: sort && "b1" }) });
    await shown();
    fireEvent.change(screen.getByRole("combobox", { name: "Sort by" }), { target: { value: "album" } });
    await settle();
    expect(h.pageReads().at(-1)!.url).toBe("/api/review/batches/b1?offset=0&limit=50&sort=album");
    fireEvent.click(screen.getByRole("button", { name: "Next albums" }));
    await settle();
    expect(h.pageReads().at(-1)!.url).toBe("/api/review/batches/b1?offset=50&limit=50&sort=album");
    expect(box("Include Sunday")).not.toBeChecked();
    expect(shownTotals().Changes).toBe("4");
    expect(h.prepares()).toHaveLength(1);
  });

  it("asks for the page now shown after a tick that failed", async () => {
    let answer!: (r: Response) => void;
    const h = renderBatch({
      pages: [acceptance({ member_count: 120 })],
      selects: [new Promise<Response>((r) => (answer = r))],
    });
    await shown();
    fireEvent.click(box("Include Sunday"));
    fireEvent.click(screen.getByRole("button", { name: "Next albums" }));
    await act(async () => answer(json({ detail: "no" }, 500)));
    await waitFor(() => expect(h.pageReads()).toHaveLength(2));
    await settle();
    for (const r of h.pageReads()) expect(r.url).toContain("offset=50");
    expect(dialog()).toHaveTextContent("Albums 51–");
  });

  it("prepares anew for another scope, with everything ticked, and says the selection was reset", async () => {
    const two = acceptance({
      id: "b2",
      scope: { kind: "category", filter: "check:no-cover-art", label: "No cover art" },
      member_count: 2,
    });
    const h = renderBatch({ options: [ALL, CATEGORY], pages: [acceptance(), two] });
    await shown();
    fireEvent.change(screen.getByRole("combobox", { name: "Scope" }), { target: { value: "category" } });
    await waitFor(() => expect(dialog()).toHaveTextContent("Category “No cover art” · 2 albums"));
    expect(h.discards().map((d) => d.url)).toEqual(["/api/review/batches/b1"]);
    expect(h.prepares()[1]!.body).toEqual(CATEGORY.request);
    expect(dialog()).toHaveTextContent("The selection was reset: every eligible change is ticked again.");
  });

  it("says that Review has new items, and does not move the list", async () => {
    const moved = acceptance({ new_items_in_review: true, members: [] });
    const h = renderBatch({ page: () => moved });
    await shown();
    await act(async () => void h.qc.setQueryData(["review"], snapshot()));
    await waitFor(() =>
      expect(dialog()).toHaveTextContent("Review has new items that are not part of this batch."),
    );
    expect(listed().getAllByRole("checkbox", { name: /^Include / })).toHaveLength(4);
    expect(h.prepares()).toHaveLength(1);
  });
});

describe("a large batch", () => {
  const many = (offset: number) =>
    acceptance({
      member_count: 10_000,
      offset,
      totals: totals(10_000, 10_000, 80_000, 10_000),
      members: Array.from({ length: 50 }, (_, i) => member(`m${offset + i}`, `Album ${offset + i}`, ["cover"])),
    });

  it("asks for one page at a time and mounts no more images than rows", async () => {
    const h = renderBatch({ pages: [many(0)], page: many });
    await shown();
    expect(listed().getAllByRole("img")).toHaveLength(50);
    expect(dialog()).toHaveTextContent("Albums 1–50 of 10000");
    expect(h.pageReads()).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "Next albums" }));
    await settle();
    expect(listed().getAllByRole("img")).toHaveLength(50);
    expect(dialog()).toHaveTextContent("Albums 51–100 of 10000");
    expect(h.pageReads()).toHaveLength(1);
  });
});

describe("approval", () => {
  it("sends one request for a double click or a repeated Enter", async () => {
    const h = renderBatch();
    await shown();
    fireEvent.click(approve());
    fireEvent.click(screen.getByRole("button", { name: /^Approv/ }));
    await settle();
    expect(h.approvals()).toHaveLength(1);
    expect(h.approvals()[0]!.body).toMatchObject({ totals_digest: "d1" });
    expect(String(h.approvals()[0]!.body.request_key).length).toBeGreaterThanOrEqual(8);
  });

  it("repeats a lost approval with the same key", async () => {
    const h = renderBatch({ approvals: [new TypeError("network"), json({ batch_id: "b1" }, 200)] });
    await shown();
    fireEvent.click(approve());
    await waitFor(() => expect(dialog()).toHaveTextContent("No answer came back."));
    fireEvent.click(approve());
    await settle();
    const [one, two] = h.approvals();
    expect(two!.body.request_key).toBe(one!.body.request_key);
    expect(dialog()).toHaveTextContent("Saving");
  });

  it.each([
    ["totals_changed", 409, { reason: "totals_changed" }],
    ["batch_gone", 410, { code: "batch_gone" }],
  ] as const)("prepares again after %s and approves nothing", async (_name, status, keys) => {
    const h = renderBatch({ approvals: [refusal(status, keys)] });
    await shown();
    fireEvent.click(approve());
    await waitFor(() => expect(h.prepares()).toHaveLength(2));
    await shown();
    expect(h.approvals()).toHaveLength(1);
    expect(dialog()).toHaveTextContent("Nothing was saved.");
  });

  it("keeps the preview and says why when it cannot be approved now", async () => {
    const h = renderBatch({ approvals: [refusal(409, { reason: "scan_running" }, "A library scan is running.")] });
    await shown();
    fireEvent.click(approve());
    await waitFor(() => expect(dialog()).toHaveTextContent("A library scan is running."));
    expect(h.prepares()).toHaveLength(1);
    expect(approve()).toBeEnabled();
  });

  it("discards the batch when closed before approval", async () => {
    const h = renderBatch();
    await shown();
    h.close();
    await settle();
    expect(h.discards().map((d) => d.url)).toEqual(["/api/review/batches/b1"]);
  });

  it("does not take the batch away when closed while Approve is on its way", async () => {
    let answer!: (r: Response) => void;
    const h = renderBatch({ approvals: [new Promise<Response>((r) => (answer = r))] });
    await shown();
    fireEvent.click(approve());
    fireEvent.click(box("Include Sunday"));
    h.close();
    await settle();
    expect(h.approvals()).toHaveLength(1);
    expect(h.discards(), "it would undo the press").toHaveLength(0);
    expect(h.selects(), "nothing changes what was approved").toHaveLength(0);
    await act(async () => answer(refusal(409, { reason: "totals_changed" })));
    await settle();
    expect(h.prepares(), "closed: nothing is prepared again").toHaveLength(1);
  });

  it("does not stop or discard a run by closing", async () => {
    const h = renderBatch();
    await shown();
    fireEvent.click(approve());
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    h.close();
    await settle();
    expect(h.discards()).toHaveLength(0);
    expect(h.sent.filter((s) => s.url.endsWith("/stop"))).toHaveLength(0);
  });
});

describe("the run", () => {
  const running = (saved: number) =>
    batchDetail([result("ti", "Tides")], { state: "running", member_count: 100, counts: { saved } });

  const refresh = (h: ReturnType<typeof renderBatch>) =>
    act(async () => {
      await h.qc.invalidateQueries({ queryKey: ["album-batches"] });
    });

  it("shows progress, stops after the album in hand, and ends with its counts", async () => {
    // The album in hand has a save with no end yet.
    let now = batchDetail([result("ti", "Tides")], { state: "running", member_count: 100, counts: { saved: 3, unfinished: 1 } });
    const h = renderBatch({ run: () => now });
    await shown();
    fireEvent.click(approve());
    const bar = await screen.findByRole("progressbar", { name: "Batch progress" });
    await waitFor(() => expect(bar).toHaveAttribute("aria-valuenow", "3"));
    expect(dialog()).toHaveTextContent("3 of 100 albums done");
    expect(dialog()).not.toHaveTextContent("unfinished");
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    await waitFor(() => expect(dialog()).toHaveTextContent("Finishing the album in hand"));
    expect(h.sent.filter((s) => s.method === "POST" && s.url === "/api/album-batches/b1/stop")).toHaveLength(1);
    now = batchDetail([result("ti", "Tides"), result("su", "Sunday", { outcome: "not_reached", save_id: null })], {
      state: "stopped",
      member_count: 100,
      counts: { saved: 4, not_reached: 96 },
    });
    await refresh(h);
    await waitFor(() => expect(dialog()).toHaveTextContent("Stopped"));
    expect(dialog()).toHaveTextContent("4 saved, 96 not reached");
    expect(dialog()).toHaveTextContent("4 of 100 albums done");
    expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
    expect(screen.getByRole("button", { name: "Close" })).toBeInTheDocument();
  });

  it.each([
    ["finished", { saved: 4 }, "Finished", "4 saved"],
    ["finished_with_problems", { saved: 3, skipped: 1 }, "Finished with problems", "3 saved, 1 skipped"],
    ["interrupted", { saved: 1, not_reached: 3 }, "Interrupted", "1 saved, 3 not reached"],
  ] as const)("says how a batch %s", async (state, counts, words, text) => {
    renderBatch({ run: () => batchDetail([result("ti", "Tides")], { state, counts, member_count: 4 }) });
    await shown();
    fireEvent.click(approve());
    await waitFor(() => expect(dialog()).toHaveTextContent(words));
    expect(dialog()).toHaveTextContent(text);
  });

  it("announces the start and the end, and at most every ten seconds between", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    let now = running(0);
    const h = renderBatch({ run: () => now });
    await shown();
    fireEvent.click(approve());
    await screen.findByRole("progressbar");
    const said: string[] = [];
    const hear = () => {
      if (announced() && announced() !== said.at(-1)) said.push(announced()!);
    };
    await waitFor(() => expect(announced()).toBe("Saving the batch: 100 albums."));
    hear();
    for (let s = 1; s <= 25; s++) {
      vi.setSystemTime(Date.now() + 1000);
      now = running(s);
      await refresh(h);
      await settle();
      hear();
    }
    now = batchDetail([result("ti", "Tides")], { state: "finished", member_count: 100, counts: { saved: 100 } });
    await refresh(h);
    await waitFor(() => expect(announced()).toBe("Batch finished: 100 saved."));
    hear();
    expect(said).toEqual([
      "Saving the batch: 100 albums.",
      "10 of 100 albums done.",
      "20 of 100 albums done.",
      "Batch finished: 100 saved.",
    ]);
  }, 20_000);
});

describe("by keyboard", () => {
  it("reaches every control, each with a name and state", async () => {
    renderBatch({ options: [ALL, CATEGORY], pages: [acceptance({ member_count: 120 })] });
    await shown();
    for (const el of dialog().querySelectorAll<HTMLElement>("button, input, select, a[href]")) {
      expect(el).toHaveAccessibleName();
      expect(el.tabIndex, el.outerHTML).toBeGreaterThanOrEqual(0);
    }
    for (const name of ["Close", "Cancel", "Previous albums", "Next albums"]) {
      expect(screen.getByRole("button", { name })).toBeInTheDocument();
    }
    expect(dialog()).toHaveAccessibleName("Batch: All matching albums · 120 albums");
  });
});
