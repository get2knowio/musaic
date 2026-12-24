import { afterEach, describe, expect, it } from "vitest";

import {
  clearSelection,
  noteSelectionRename,
  pruneSelection,
  selectAll,
  selectedAlbums,
  selectFor,
  toggleSelected,
} from "@/lib/reviewSelection";

const chosen = () => [...selectedAlbums()].sort();

afterEach(clearSelection);

describe("the albums selected in Review", () => {
  it("toggles, selects a whole list and clears", () => {
    toggleSelected("a");
    toggleSelected("b");
    toggleSelected("a");
    expect(chosen()).toEqual(["b"]);
    selectAll(["a", "b", "c"]);
    expect(chosen()).toEqual(["a", "b", "c"]);
    clearSelection();
    expect(chosen()).toEqual([]);
  });

  it("follows a rename, and counts two albums merged into one once", () => {
    selectAll(["a", "b", "c"]);
    noteSelectionRename("a", "a2");
    expect(chosen()).toEqual(["a2", "b", "c"]);
    noteSelectionRename("b", "a2");
    expect(chosen()).toEqual(["a2", "c"]);
    // A rename of an album that is not selected selects nothing.
    noteSelectionRename("z", "z2");
    expect(chosen()).toEqual(["a2", "c"]);
  });

  it("drops an album that no longer matches", () => {
    selectAll(["a", "b"]);
    pruneSelection(new Set(["b", "c"]));
    expect(chosen()).toEqual(["b"]);
  });

  it("is cleared by another filter, not by the same one", () => {
    selectFor("all");
    toggleSelected("a");
    selectFor("all");
    expect(chosen()).toEqual(["a"]);
    selectFor("check.no-cover-art");
    expect(chosen()).toEqual([]);
  });
});
