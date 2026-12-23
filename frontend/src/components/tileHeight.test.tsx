/** Every tile has the same caption lines, whatever it has to say (spec 010, N3). */
import { describe, expect, it, vi } from "vitest";
import { render } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";

import SkeletonTile from "@/components/SkeletonTile";
import Tile from "@/components/Tile";
import type { Album, Job } from "@/lib/types";
import { makeAlbum, makeJob } from "@/test/fixtures";

const tile = (album: Album, activeJob: Job | null = null, coverFailed = false) => (
  <Tile
    album={album}
    activeJob={activeJob}
    coverFailed={coverFailed}
    onCoverError={vi.fn()}
    search=""
    state={null}
    isOpen={false}
    replace={false}
  />
);

/** The caption's lines: how many, and what sets the height of each. */
function caption(root: Element) {
  const lines = [...root.querySelectorAll("[data-caption] > *")];
  return lines.map((line) => line.className.split(" ").filter((c) => /^(text-(xs|sm|\[)|mt-|h-|leading-)/.test(c)).sort());
}

const full = makeAlbum({ id: "full", year: "1999", track_count: 12 });
const CASES: [string, React.ReactElement][] = [
  ["year and track count", tile(full)],
  ["neither", tile(makeAlbum({ id: "none", year: "", track_count: 0 }))],
  ["missing", tile(makeAlbum({ id: "gone", missing_since: "2026-03-04T00:00:00Z" }))],
  ["badge", tile(full, makeJob({ album_id: "full" }))],
  ["failed cover", tile(full, null, true)],
];

describe("tile height", () => {
  it.each(CASES)("%s: three caption lines, each always present", (_, element) => {
    const { container } = render(<MemoryRouter>{element}</MemoryRouter>);
    const lines = [...container.querySelectorAll("[data-caption] > *")];
    expect(lines).toHaveLength(3);
    // A line with nothing to say still takes its place.
    for (const line of lines) expect(line.textContent !== "" || line.className.includes("empty:before:content-")).toBe(true);
    const reference = render(<MemoryRouter>{tile(full)}</MemoryRouter>);
    expect(caption(container)).toEqual(caption(reference.container));
  });

  it("the placeholder of a running scan too", () => {
    const skeleton = render(<SkeletonTile />);
    expect(skeleton.container.querySelectorAll("[data-caption] > *")).toHaveLength(3);
  });
});
