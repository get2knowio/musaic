/** Spec 014, US7: the dialog opened with a source other than an edition. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/react";

import type { ChangesSource } from "@/lib/albumChanges";
import { change, HELD, held, json, NOTHING, open, plan, PREVIEW, serve } from "@/test/editions";

afterEach(() => {
  vi.unstubAllGlobals();
  sessionStorage.clear();
});

const ART = { token: "t1", mime: "image/jpeg", width: 4, height: 4 };
const GENRE = change("genre", { field: "genre", old: null, new: "Soul", ticked: false, source: "stored_match" });
const TITLE = change("title", { source: "stored_match" });

/** The preview requests the dialog made, and every request that was not a read. */
const previews = (w: ReturnType<typeof serve>) => w.calls("POST", "/api/albums/a1/editions/preview");
const writes = (w: ReturnType<typeof serve>) =>
  w.sent.filter((s) => s.method !== "GET" && !s.url.endsWith("/editions/preview"));

const openWith = (source: ChangesSource) => open("a1", () => {}, source);

describe("each source", () => {
  it.each([
    [{ kind: "stored_match" }, { sources: [{ kind: "stored_match" }] }],
    [{ kind: "file_names" }, { sources: [{ kind: "file_names" }] }],
    [{ kind: "supplied_cover", art: ART }, { sources: [{ kind: "supplied_cover" }], staged_art: "t1" }],
  ] as [ChangesSource, object][])("%o is previewed and nothing is written", async (source, body) => {
    const world = serve({ [HELD]: NOTHING, [PREVIEW]: plan("", [TITLE]) });
    openWith(source);
    await screen.findByRole("heading", { name: "Review changes" });
    await waitFor(() => expect(previews(world).length).toBeGreaterThan(0));
    expect(previews(world)[0].body).toEqual(body);
    await screen.findByRole("region", { name: "What approving saves" });
    expect(writes(world)).toEqual([]);
  });

  it("starts with what the preview ticked, and ticking says what is wanted", async () => {
    const world = serve({ [HELD]: held(), [PREVIEW]: plan("", [TITLE, GENRE]) });
    openWith({ kind: "stored_match" });
    const genre = await screen.findByRole("checkbox", { name: /genre/i });
    expect(genre).not.toBeChecked();
    fireEvent.click(genre);
    await waitFor(() => expect(previews(world).at(-1)!.body).toHaveProperty("ticked"));
    expect((previews(world).at(-1)!.body as { ticked: string[] }).ticked).toEqual(["genre", "title"]);
  });

  it("words what is outstanding from a save as the earlier approval's", async () => {
    const left = change("title", { source: "files", certainty: "unknown" });
    serve({ [HELD]: NOTHING, [PREVIEW]: plan("", [left]) });
    openWith({ kind: "save", saveId: "s_1" });
    expect(await screen.findByText("From your earlier approval")).toBeInTheDocument();
    expect(screen.queryByText(/not certain/)).not.toBeInTheDocument();
  });

  it("says when two sources disagree", async () => {
    const conflict = change("title", {
      group: "conflict",
      ticked: false,
      reason: { code: "sources_disagree", with: null, detail: null },
    });
    serve({ [HELD]: held(), [PREVIEW]: plan("", [conflict]) });
    openWith({ kind: "stored_match" });
    expect(await screen.findByText("Two sources disagree; neither is chosen for you.")).toBeInTheDocument();
  });

  it("says so when the lookup finds no match", async () => {
    serve({
      [HELD]: NOTHING,
      [PREVIEW]: () => json({ detail: "look it up", reason: "lookup_needed" }, 409),
      "GET /api/albums/a1/resolution": {},
    });
    openWith({ kind: "stored_match" });
    fireEvent.click(await screen.findByRole("button", { name: "Look up" }));
    expect(await screen.findAllByText(/The lookup found no match/)).not.toHaveLength(0);
  });

  it("offers the lookup when nothing is held, and only when asked", async () => {
    let looked = false;
    const world = serve({
      [HELD]: NOTHING,
      [PREVIEW]: () => (looked ? plan("", [TITLE]) : json({ detail: "look it up", reason: "lookup_needed" }, 409)),
      "GET /api/albums/a1/resolution": () => {
        looked = true;
        return {};
      },
    });
    openWith({ kind: "stored_match" });
    const lookUp = await screen.findByRole("button", { name: "Look up" });
    // Nothing is being worked out until that is pressed.
    expect(screen.queryByText("Working out the changes…")).not.toBeInTheDocument();
    expect(screen.queryByText("The changes are still being worked out.")).not.toBeInTheDocument();
    expect(world.calls("GET", "/api/albums/a1/resolution")).toEqual([]);
    fireEvent.click(lookUp);
    await screen.findByRole("region", { name: "What approving saves" });
    expect(screen.queryByRole("button", { name: "Look up" })).toBeNull();
  });
});
