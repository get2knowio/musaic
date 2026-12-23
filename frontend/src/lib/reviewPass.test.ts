/** A pass through Review: skipped rows, held in memory for the visit. */
import { afterEach, describe, expect, it } from "vitest";

import { clearPass, noteRename, renamedTo, skippedRows, skipRow, unskipRows } from "@/lib/reviewPass";

afterEach(() => clearPass());

describe("the pass", () => {
  it("holds skipped rows in memory only, and forgets them on leaving", () => {
    sessionStorage.clear();
    localStorage.clear();
    skipRow("a");
    skipRow("group:4");
    expect([...skippedRows()]).toEqual(["a", "group:4"]);
    unskipRows(["a"]);
    expect([...skippedRows()]).toEqual(["group:4"]);
    clearPass();
    expect(skippedRows().size).toBe(0);
    expect(sessionStorage.length + localStorage.length).toBe(0);
  });

  it("keeps a renamed or merged album's place under its new id", () => {
    skipRow("old");
    noteRename("old", "new");
    expect([...skippedRows()]).toEqual(["new"]);
    noteRename("new", "newer");
    expect(renamedTo("old")).toBe("newer");
    expect(renamedTo("newer")).toBeNull();
  });

  it("a rename back leaves no loop", () => {
    noteRename("a", "b");
    noteRename("b", "a");
    expect(renamedTo("b")).toBe("a");
    expect(renamedTo("a")).toBeNull();
    noteRename("a", "a");
    expect(renamedTo("a")).toBeNull();
  });
});
