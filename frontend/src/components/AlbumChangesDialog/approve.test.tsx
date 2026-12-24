/** Spec 014, US1 and US4: approving exactly what was reviewed, once. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";

import { APPROVE, change, HELD, held, json, open, plan, PREVIEW, save, serve, type Sent } from "@/test/editions";
import type { ChangePlan, PlanChange } from "@/lib/types";

afterEach(() => vi.unstubAllGlobals());

const TITLE = change("title");
const COVER = change("cover", {
  kind: "cover",
  field: null,
  old: null,
  new: null,
  cover: { embedded: true, sidecars: [], new: { ref: "r1", mime: "image/jpeg", width: null, height: null } },
});

function derived(extra: Partial<ChangePlan> = {}, changes: PlanChange[] = [TITLE, COVER]) {
  return (sent: Sent) => {
    const { unticked = [] } = sent.body as { unticked?: string[] };
    return plan(
      "r1",
      changes.map((c) => ({ ...c, ticked: !unticked.includes(c.id) })),
      { effects: { catalog: 1, tags: 12, names: 2, beside: 1 }, ...extra },
    );
  };
}

async function choose() {
  const row = (await screen.findByRole("rowheader", { name: /1999/ })).closest("tr")!;
  fireEvent.click(within(row).getByRole("button", { name: /See the changes/ }));
  return screen.findByRole("region", { name: "What approving saves" });
}

const approve = () => screen.getByRole("button", { name: /^Approv/ });

describe("the approval", () => {
  it("groups what would be written, with counts, and says what a backup cannot undo", async () => {
    serve({ [HELD]: held(), [PREVIEW]: derived() });
    open();
    const region = await choose();
    const rows = within(region)
      .getAllByRole("listitem")
      .map((li) => li.textContent);
    expect(rows).toEqual([
      "Catalog entries: 1",
      "Music files with changed tags or artwork: 12",
      "Files renamed: 2",
      "Files beside the music: 1",
    ]);
    expect(region).toHaveTextContent("A catalog backup cannot undo changes to music files.");
    expect(region).toHaveTextContent("The full-size cover is fetched when you approve.");
  });

  it("is not approved by Enter in a field, by choosing an edition or by ticking", async () => {
    const world = serve({ [HELD]: held(), [PREVIEW]: derived(), [APPROVE]: { save: save("running") } });
    open();
    await choose();
    fireEvent.keyDown(screen.getByRole("combobox", { name: "Edition" }), { key: "Enter" });
    fireEvent.click(await screen.findByRole("checkbox", { name: /artwork/i }));
    await waitFor(() => expect(approve()).not.toHaveAttribute("aria-disabled", "true"));
    fireEvent.keyDown(screen.getByRole("checkbox", { name: /artwork/i }), { key: "Enter" });
    expect(world.calls("POST", "/api/albums/a1/saves")).toEqual([]);
  });

  it("sends exactly what was previewed, and the digests it answered", async () => {
    const world = serve({
      [HELD]: held(),
      [PREVIEW]: derived(),
      [APPROVE]: () => json({ save: save("running") }, 202),
      "GET /api/album-saves/s_1": { save: save("running") },
    });
    open();
    await choose();
    fireEvent.click(screen.getByRole("checkbox", { name: /artwork/i }));
    await waitFor(() => expect(approve()).not.toHaveAttribute("aria-disabled", "true"));
    fireEvent.click(approve());
    await waitFor(() => expect(world.calls("POST", "/api/albums/a1/saves")).toHaveLength(1));
    const body = world.calls("POST", "/api/albums/a1/saves")[0].body as Record<string, unknown>;
    expect(body).toMatchObject({
      release_id: "r1",
      unticked: ["cover"],
      approval: { library: "l", files: "f", settings: "s", evidence: "e", selection: "x" },
    });
    expect(body.request_key).toMatch(/^[A-Za-z0-9_-]{8,128}$/);
  });

  it.each([
    ["album_missing", "The album's folder is not there."],
    ["save_unfinished", "An interrupted save of this album is not finished."],
    ["stale", "This is out of date."],
    ["nothing_selected", "Nothing is selected."],
  ] as const)("is unavailable when blocked (%s), and says why", async (blocked, why) => {
    const world = serve({ [HELD]: held(), [PREVIEW]: derived({ blocked, approval: null }) });
    open();
    await choose();
    expect(approve()).toHaveAttribute("aria-disabled", "true");
    expect(approve()).toHaveAccessibleDescription(expect.stringContaining(why));
    fireEvent.click(approve());
    expect(world.calls("POST", "/api/albums/a1/saves")).toEqual([]);
  });

  it("sends one request for a double click and a held Enter", async () => {
    let answer: ((r: Response) => void) | null = null;
    const world = serve({
      [HELD]: held(),
      [PREVIEW]: derived(),
      [APPROVE]: () => new Promise<Response>((resolve) => (answer = resolve)),
    });
    open();
    await choose();
    fireEvent.click(approve());
    fireEvent.click(approve());
    fireEvent.keyDown(approve(), { key: "Enter", repeat: true });
    fireEvent.click(approve());
    await waitFor(() => expect(answer).not.toBeNull());
    expect(world.calls("POST", "/api/albums/a1/saves")).toHaveLength(1);
  });

  it("reuses the key when the answer was lost, and makes another for a changed selection", async () => {
    let lost = true;
    const world = serve({
      [HELD]: held(),
      [PREVIEW]: derived(),
      [APPROVE]: () => (lost ? Promise.reject(new TypeError("Failed to fetch")) : json({ save: save("running") }, 202)),
    });
    open();
    await choose();
    const keys = () =>
      world.calls("POST", "/api/albums/a1/saves").map((s) => (s.body as { request_key: string }).request_key);
    fireEvent.click(approve());
    await screen.findByText(/The approval could not be sent/);
    fireEvent.click(approve());
    await waitFor(() => expect(keys()).toHaveLength(2));
    expect(keys()[1]).toBe(keys()[0]);
    fireEvent.click(screen.getByRole("checkbox", { name: /artwork/i }));
    await waitFor(() => expect(approve()).not.toHaveAttribute("aria-disabled", "true"));
    lost = false;
    fireEvent.click(approve());
    await waitFor(() => expect(keys()).toHaveLength(3));
    expect(keys()[2]).not.toBe(keys()[0]);
  });
});
