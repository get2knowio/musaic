/** US2 and US3: exactly what choosing an edition would change. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";

import { change, HELD, held, json, open, plan, PREVIEW, serve, type Sent } from "@/test/editions";
import type { PlanChange } from "@/lib/types";

afterEach(() => vi.unstubAllGlobals());

const MATCH = change("match", { kind: "match", field: null, old: null, new: "g", marks: [], source: "edition" });
const TITLE = change("title");
const COVER = change("cover", {
  kind: "cover",
  field: null,
  old: null,
  new: null,
  requires: ["match"],
  marks: ["replacement"],
  cover: { embedded: true, sidecars: ["cover.jpg"], new: { ref: "r1", mime: "image/jpeg", width: null, height: null } },
  effects: [{ what: "write_sidecar", before: "cover.jpg", after: null }],
});
const NUMBER = change("number", {
  field: "tracknumber",
  file: "03 - Dusk.flac",
  old: "3",
  new: "1",
  marks: ["overwrite", "rename"],
  inseparable: "number_names_the_file",
  effects: [{ what: "rename", before: "03 - Dusk.flac", after: "01 - Dusk.flac" }],
});
const CLASH = change("clash", {
  field: "tracknumber",
  file: "04 - A.flac",
  group: "conflict",
  ticked: false,
  reason: { code: "rename_collision", with: "01 - A.flac", detail: null },
});
const NO_ART = change("noart", {
  kind: "cover",
  field: null,
  old: null,
  new: null,
  group: "conflict",
  ticked: false,
  reason: { code: "art_unavailable", with: null, detail: "offline" },
});
const LEFT = change("left", {
  kind: "file",
  field: "folder",
  old: "Invented - Night Drive [FLAC]",
  new: "Invented - Night Drive (2011) [FLAC]",
  group: "excluded",
  ticked: false,
  reason: { code: "folder_rename_separate", with: null, detail: null },
});

/** What the server answers for the ticks it is sent. */
function derived(sent: Sent) {
  const { release_id, unticked = [] } = sent.body as { release_id: string; unticked?: string[] };
  const mark = (c: PlanChange) => ({ ...c, ticked: c.group === "verified" && !unticked.includes(c.id) });
  if (release_id === "r2") return plan("r2", [change("other", { new: "Night Drive (Reissue)" })]);
  const offMatch = unticked.includes("match");
  return plan(
    "r1",
    [MATCH, TITLE, COVER, NUMBER, CLASH, NO_ART, LEFT].filter((c) => !(offMatch && c.id === "cover")).map(mark),
    { removed: offMatch ? [{ id: "cover", needed: "match", kind: "cover", field: null, file: null }] : [] },
  );
}

async function choose(year = "1999") {
  const row = (await screen.findByRole("rowheader", { name: new RegExp(year) })).closest("tr")!;
  fireEvent.click(within(row).getByRole("button", { name: /See the changes/ }));
}

describe("the preview of changes", () => {
  it("gives old, new, source and certainty, marks in words, and three groups", async () => {
    serve({ [HELD]: held(), [PREVIEW]: derived });
    open();
    await choose();
    const suggested = await screen.findByRole("region", { name: "Suggested changes" });
    expect(screen.getByRole("region", { name: "Conflicts for you to settle" })).toBeInTheDocument();
    const left = screen.getByRole("region", { name: "Left out" });
    expect(suggested).toHaveTextContent("Old title");
    expect(suggested).toHaveTextContent("From the chosen edition · likely");
    expect(suggested).toHaveTextContent("Overwrites a value");
    expect(suggested).toHaveTextContent("Replaces artwork");
    expect(suggested).toHaveTextContent("Renames a file");
    expect(suggested).toHaveTextContent("Renames 03 - Dusk.flac to 01 - Dusk.flac");
    expect(suggested).toHaveTextContent("One choice: the file's name is built from its track number.");
    const numberBoxes = within(suggested).getAllByRole("checkbox", { name: /03 - Dusk/ });
    expect(numberBoxes).toHaveLength(1);
    const conflicts = screen.getByRole("region", { name: "Conflicts for you to settle" });
    expect(conflicts).toHaveTextContent("Another file already has the new name: 01 - A.flac.");
    expect(conflicts).toHaveTextContent("The artwork is not available: offline.");
    expect(within(conflicts).queryByRole("checkbox")).toBeNull();
    expect(left).toHaveTextContent("Renaming is a separate step");
    expect(screen.getByText(/Only what is ticked is saved/)).toBeInTheDocument();
    // Nothing writes but Approve.
    expect(screen.queryByRole("button", { name: /apply|save|fix/i })).toBeNull();
    expect(screen.getByRole("button", { name: "Approve" })).toBeInTheDocument();
  });

  it("a match that is saved already is said to be kept as the collector's choice", async () => {
    const kept = change("match", { kind: "match", field: null, old: "r1", new: "r1", marks: [], source: "stored_match" });
    serve({ [HELD]: held(), [PREVIEW]: () => plan("r1", [kept, TITLE]) });
    open();
    await choose();
    expect(await screen.findByText(/Keeps the saved match as your choice/)).toBeInTheDocument();
    expect(screen.queryByText(/in place of the saved match/)).toBeNull();
  });

  it("another edition shows no value of the first while it loads", async () => {
    let answer: ((r: Response) => void) | null = null;
    serve({
      [HELD]: held(),
      [PREVIEW]: (s: Sent) =>
        (s.body as { release_id: string }).release_id === "r2"
          ? new Promise<Response>((resolve) => (answer = resolve))
          : derived(s),
    });
    open();
    await choose();
    await screen.findByRole("region", { name: "Suggested changes" });
    fireEvent.change(screen.getByRole("combobox", { name: "Edition" }), { target: { value: "r2" } });
    expect(screen.queryByText("Old title")).toBeNull();
    expect(screen.queryByRole("region", { name: "Suggested changes" })).toBeNull();
    await waitFor(() => expect(answer).not.toBeNull());
    answer!(json(plan("r2", [change("other", { new: "Night Drive (Reissue)" })])));
    expect(await screen.findByText("Night Drive (Reissue)")).toBeInTheDocument();
  });

  it("unticking takes the cover along in one request, and it comes back unticked", async () => {
    const world = serve({ [HELD]: held(), [PREVIEW]: derived });
    open();
    await choose();
    const match = await screen.findByRole("checkbox", { name: /catalog match/i });
    fireEvent.click(match);
    expect(await screen.findByText("Removed the artwork: it needs the catalog match.")).toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: /artwork/i })).toBeNull();
    const posts = () => world.calls("POST", "/api/albums/a1/editions/preview");
    expect(posts()).toHaveLength(2);
    expect((posts()[1].body as { unticked: string[] }).unticked).toEqual(["cover", "match"]);
    fireEvent.click(screen.getByRole("checkbox", { name: /catalog match/i }));
    const cover = await screen.findByRole("checkbox", { name: /artwork/i });
    expect(cover).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: /catalog match/i })).toBeChecked();
    expect(posts()).toHaveLength(3);
    const writes = world.sent.filter((s) => s.method !== "GET" && !s.url.startsWith("/api/albums/a1/editions/"));
    expect(writes).toEqual([]);
  });

  it("goes back to the comparison", async () => {
    serve({ [HELD]: held(), [PREVIEW]: derived });
    open();
    await choose();
    fireEvent.click(await screen.findByRole("button", { name: "Back to the comparison" }));
    expect(await screen.findByRole("table", { name: "Editions beside your files" })).toBeInTheDocument();
  });

  it("in Manual sends what is ticked, and a mode change clears the ticks and says so", async () => {
    let mode = "manual";
    const world = serve({
      "GET /api/settings": () => ({ cleanup_mode: mode }),
      [HELD]: held(),
      [PREVIEW]: (s: Sent) => {
        const { ticked = [] } = s.body as { ticked?: string[] };
        return plan(
          "r1",
          [MATCH, TITLE, COVER].map((c) => ({ ...c, ticked: mode === "assisted" || ticked.includes(c.id) })),
        );
      },
    });
    const view = open();
    await choose();
    const cover = await screen.findByRole("checkbox", { name: /artwork/i });
    await waitFor(() => expect(cover).not.toBeChecked());
    fireEvent.click(cover);
    // What it needs comes with it.
    await waitFor(() => expect(screen.getByRole("checkbox", { name: /catalog match/i })).toBeChecked());
    const posts = () => world.calls("POST", "/api/albums/a1/editions/preview");
    await waitFor(() => expect(posts().at(-1)!.body).toMatchObject({ ticked: ["cover", "match"] }));

    mode = "assisted";
    await view.qc.refetchQueries({ queryKey: ["settings"] });
    await waitFor(() =>
      expect(screen.getByRole("status", { name: "Comparison status" })).toHaveTextContent(
        "Cleanup mode is now Assisted. Your ticks were cleared.",
      ),
    );
    await waitFor(() => {
      for (const box of screen.getAllByRole("checkbox")) expect(box).toBeChecked();
    });
  });

  const ticksAcross = async (from: string, to: string) => {
    let mode = from;
    serve({
      "GET /api/settings": () => ({ cleanup_mode: mode }),
      [HELD]: held(),
      [PREVIEW]: () => plan("r1", [MATCH, TITLE, COVER].map((c) => ({ ...c, ticked: true }))),
    });
    const view = open();
    await choose();
    const cover = await screen.findByRole("checkbox", { name: /artwork/i });
    fireEvent.click(cover);
    await waitFor(() => expect(cover).not.toBeChecked());
    mode = to;
    await view.qc.refetchQueries({ queryKey: ["settings"] });
    await act(() => new Promise<void>((done) => setTimeout(done, 20)));
    return screen.getByRole("status", { name: "Comparison status" });
  };

  it("Assisted to Intelligent automation keeps the ticks and says nothing", async () => {
    const status = await ticksAcross("assisted", "intelligent");
    expect(status).not.toHaveTextContent(/cleanup mode/i);
    expect(screen.getByRole("checkbox", { name: /artwork/i })).not.toBeChecked();
  });

  it("Intelligent automation to Manual still clears them", async () => {
    const status = await ticksAcross("intelligent", "manual");
    await waitFor(() => expect(status).toHaveTextContent("Cleanup mode is now Manual. Your ticks were cleared."));
  });
});
