/** Spec 014: what became of a save, while it runs and after. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";

import { resetAlbumSaveMemory } from "@/lib/albumSave";
import { MockEventSource } from "@/test/setup";
import {
  APPROVE,
  change,
  CURRENT,
  HELD,
  held,
  json,
  open,
  plan,
  PREVIEW,
  save,
  serve,
  step,
  type Sent,
} from "@/test/editions";
import type { AlbumSave } from "@/lib/types";

afterEach(() => {
  resetAlbumSaveMemory();
  vi.unstubAllGlobals();
});

const PLAN = plan("r1", [change("title")], { effects: { catalog: 0, tags: 1, names: 0, beside: 0 } });
const emit = (name: string, data: object = {}) => act(() => MockEventSource.last!.emit(name, data));
const said = () => screen.getByRole("status", { name: "Comparison status" }).textContent;
const GET = "GET /api/album-saves/s_1";

async function approve() {
  const row = (await screen.findByRole("rowheader", { name: /1999/ })).closest("tr")!;
  fireEvent.click(within(row).getByRole("button", { name: /See the changes/ }));
  await screen.findByRole("region", { name: "What approving saves" });
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
}

function world(state: { save: AlbumSave }, extra: Record<string, unknown> = {}) {
  return serve({
    [HELD]: held(),
    [PREVIEW]: PLAN,
    [APPROVE]: () => json({ save: state.save }, 202),
    [GET]: () => ({ save: state.save }),
    ...extra,
  });
}

describe("the outcome of a save", () => {
  it("shows the save running, then its end, announced once each, without going stale", async () => {
    const state = { save: save("running") };
    world(state);
    open();
    await approve();
    expect(await screen.findByRole("region", { name: "Saving" })).toHaveTextContent("You can close this");
    expect(said()).toBe("Saving the approved changes.");
    // The save's own writes are not news to this dialog.
    emit("AlbumTagsChanged", { album_id: "a1" });
    emit("AlbumSaveChanged", { album_id: "a1", save_id: "s_1" });
    expect(screen.queryByText(/The album has changed since/)).toBeNull();
    state.save = save("confirmed", [step("s1", { outcome: "confirmed" })]);
    emit("AlbumSaveChanged", { album_id: "a1", save_id: "s_1" });
    const region = await screen.findByRole("region", { name: "Saved" });
    expect(region).toHaveTextContent("Title in 01 - Dusk.flac");
    expect(region).toHaveTextContent("Saved");
    expect(said()).toBe("Saved: every approved change was saved.");
    expect(screen.queryByRole("button", { name: "Preview what is outstanding" })).toBeNull();
  });

  it("gives each outcome and its reason, and offers the outstanding preview", async () => {
    const state = {
      save: save("partly_saved", [
        step("s1", { outcome: "confirmed" }),
        step("s2", { file: "02 - A.flac", change_ids: ["b"], outcome: "failed", reason: "not_writable" }),
        step("s3", { group: "names", change_ids: ["c"], summary: { field: null, old: "1.flac", new: "01.flac" }, outcome: "skipped" }),
        step("s4", { group: "catalog", file: null, change_ids: ["d"], summary: { field: "match", old: null, new: "r1" }, outcome: "unverified", reason: "io" }),
        step("s5", { file: "03 - B.flac", change_ids: ["e"], outcome: "failed", reason: "interrupted" }),
      ]),
    };
    const w = world(state);
    open();
    await approve();
    const region = await screen.findByRole("region", { name: "Partly saved" });
    expect(region).toHaveTextContent("Not saved: the file cannot be written");
    expect(region).toHaveTextContent("Rename 1.flac to 01.flac");
    expect(region).toHaveTextContent("Skipped: something it needs was not saved");
    expect(region).toHaveTextContent("Unverified");
    expect(region).toHaveTextContent("Not saved: the save was interrupted");
    w.answers[PREVIEW] = plan("", [change("o", { new: "Outstanding" })], { derived_from: "d9" });
    fireEvent.click(screen.getByRole("button", { name: "Preview what is outstanding" }));
    expect(await screen.findByText("Outstanding")).toBeInTheDocument();
    const last = w.calls("POST", "/api/albums/a1/editions/preview").at(-1)!.body;
    expect(last).toMatchObject({ sources: [{ kind: "save", save_id: "s_1" }] });
    expect(screen.queryByRole("combobox", { name: "Edition" })).toBeNull();
  });

  it("shows the same save after closing and reopening", async () => {
    const state = { save: save("running") };
    world(state);
    const view = open();
    await approve();
    await screen.findByRole("region", { name: "Saving" });
    view.show(null);
    state.save = save("confirmed", [step("s1", { outcome: "confirmed" })]);
    view.show("a1");
    expect(await screen.findByRole("region", { name: "Saved" })).toBeInTheDocument();
  });

  it("an unfinished save is checked against the files on opening", async () => {
    const unfinished = save("unfinished", [step("s1")]);
    const ended = save("partly_saved", [step("s1", { outcome: "failed", reason: "interrupted" })]);
    const w = world(
      { save: unfinished },
      {
        [CURRENT]: { save: unfinished },
        "POST /api/album-saves/s_1/reconcile": () => {
          w.answers[GET] = { save: ended };
          return { save: ended };
        },
      },
    );
    open();
    expect(await screen.findByRole("region", { name: "Partly saved" })).toHaveTextContent(
      "Not saved: the save was interrupted",
    );
    expect(w.calls("POST", "/api/album-saves/s_1/reconcile")).toHaveLength(1);
    expect(w.calls("POST", "/api/albums/a1/saves")).toEqual([]);
  });

  it("a refused approval names what changed and keeps no tick on a changed value", async () => {
    let now = plan("r1", [change("a", { new: "First" }), change("b", { field: "year", old: "1998", new: "1999" })]);
    const w = serve({
      [HELD]: held(),
      [PREVIEW]: (s: Sent) => {
        const { unticked = [] } = s.body as { unticked?: string[] };
        return { ...now, changes: now.changes.map((c) => ({ ...c, ticked: !unticked.includes(c.id) })) };
      },
      [APPROVE]: () => json({ detail: "The album changed.", reason: "stale", changed: ["files", "settings"] }, 409),
    });
    open();
    await approve();
    expect(await screen.findByText(/Nothing was written/)).toHaveTextContent(
      "a file changed and a naming setting changed",
    );
    now = plan("r1", [change("a", { new: "Second" }), change("b", { field: "year", old: "1998", new: "1999" })], {
      derived_from: "d2",
    });
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    await screen.findByText("Second");
    await waitFor(() => expect(screen.getByRole("checkbox", { name: /title/i })).not.toBeChecked());
    expect(screen.getByRole("checkbox", { name: /year/i })).toBeChecked();
    expect(w.calls("POST", "/api/albums/a1/saves")).toHaveLength(1);
  });
});

describe("what a rewritten file could not keep", () => {
  it("is listed with the save's results", async () => {
    const warnings = ["01 - Dusk.flac: This file had 1 other hard link."];
    world({ save: save("confirmed", [step("s1", { outcome: "confirmed" })], { warnings }) });
    open();
    await approve();
    expect(await screen.findByText(warnings[0])).toBeInTheDocument();
  });
});
