/** US1: the held editions beside the album on disk. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { screen, within } from "@testing-library/react";

import { comparison, edition, HELD, held, NOTHING, open, ORIGINAL, serve } from "@/test/editions";

afterEach(() => vi.unstubAllGlobals());

const rowOf = async (name: RegExp) => (await screen.findByRole("rowheader", { name })).closest("tr")!;

describe("comparing editions", () => {
  it("is headed by the question and sets each edition beside the files", async () => {
    serve({ [HELD]: held() });
    open();
    expect(await screen.findByRole("dialog", { name: "Which edition do you own?" })).toBeInTheDocument();
    const table = await screen.findByRole("table", { name: "Editions beside your files" });
    expect([...table.querySelectorAll(":scope > thead th")].map((h) => h.textContent)).toEqual([
      "Edition",
      "Released",
      "Pressing",
      "Tracks",
      "Artwork",
      "Compared with your files",
    ]);
    const disk = await rowOf(/^Your files/);
    expect(disk).toHaveTextContent("1 track");
    const reissue = await rowOf(/2011/);
    expect(reissue).toHaveTextContent("2011-05-02");
    expect(reissue).toHaveTextContent("2 tracks");
    expect(reissue).toHaveTextContent("This looks like an incomplete copy of this edition.");
    expect(reissue).toHaveTextContent("1 track is missing from the end");
    expect(reissue).toHaveTextContent("Not on disk: 2. Tail Lights");
    // A gap is a word, never a colour alone.
    expect(reissue).toHaveTextContent("Unknown");
    expect(within(reissue).getByRole("img", { name: /Artwork of the edition/ })).toBeDefined();
  });

  it("shows titles and lengths track by track, and an unknown length as a word", async () => {
    serve({ [HELD]: held() });
    open();
    const reissue = await rowOf(/2011/);
    const tracks = within(reissue).getByRole("table", { name: /Track by track/, hidden: true });
    expect(tracks).toHaveTextContent("Tail Lights");
    expect(tracks).toHaveTextContent("3:01");
    expect(tracks).toHaveTextContent("Unknown");
  });

  it("says when editions cannot be told apart, and never marks one as owned", async () => {
    serve({ [HELD]: held({ indistinguishable: [["r1", "r3"]], editions: [ORIGINAL, edition("r3", { country: "US" })] }) });
    open();
    expect(await screen.findByText(/cannot be told apart/)).toBeInTheDocument();
    expect(screen.queryByText(/you own this|owned/i)).toBeNull();
  });

  it("with nothing held it says so, offers a lookup and Skip, and contacts nobody", async () => {
    const world = serve({ [HELD]: NOTHING, "GET /api/agent/pairings": [] });
    open();
    expect(await screen.findByText("No editions have been looked up for this album.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Look up editions" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Skip" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /assistant/i })).toBeNull();
    expect(world.sent.filter((s) => s.method !== "GET")).toEqual([]);
    expect(world.calls("GET", "/api/albums/a1/editions")).toHaveLength(1);
  });

  it("a Missing album is compared with no changes on offer", async () => {
    serve({
      [HELD]: held({
        presence: "missing",
        files: [],
        editions: [edition("r1", { comparison: comparison({ reading: "cannot_tell", reasons: [{ code: "album_missing", count: null }], paired: [], disc_counts: [] }) })],
      }),
    });
    open();
    expect(await screen.findByText(/so no changes are offered/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /See the changes/ })).toBeNull();
  });

  it("points at the disc-layout decision and a waiting suggestion", async () => {
    serve({ [HELD]: held({ multi_disc: true, research_waiting: true, truncated: { shown: 100, total: 140, reason: null } }) });
    open();
    expect(await screen.findByRole("link", { name: /disc layout/i })).toHaveAttribute(
      "href",
      "/review?check=multi-disc-layout",
    );
    expect(screen.getByRole("link", { name: /suggestion/i })).toHaveAttribute("href", "/review?album=a1");
    expect(screen.getByText("Showing 100 of 140 editions.")).toBeInTheDocument();
  });
});
