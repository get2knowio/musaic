/**
 * Unticking takes every dependent along; ticking again brings them back
 * unticked, never silently (FR-024, FR-025).
 */
import { describe, expect, it } from "vitest";

import { NO_TICKS, removedSentence, toggle, untickedFor, type Ticks } from "@/lib/editionPlan";
import type { PlanChange, RemovedChange } from "@/lib/types";

const change = (id: string, requires: string[] = [], extra: Partial<PlanChange> = {}): PlanChange => ({
  id,
  kind: "tag",
  group: "verified",
  reason: null,
  file: null,
  field: id,
  old: null,
  new: "x",
  files: [],
  cover: null,
  source: "edition",
  certainty: "likely",
  marks: [],
  effects: [],
  requires,
  inseparable: null,
  ticked: true,
  ...extra,
});

// match <- cover <- sidecar; a title on its own.
const CHANGES = [change("match"), change("cover", ["match"]), change("sidecar", ["cover"]), change("title")];

describe("ticks", () => {
  it("unticking takes every dependent along, through chains", () => {
    const t = toggle(NO_TICKS, "match", false, CHANGES);
    expect(untickedFor(t)).toEqual(["cover", "match", "sidecar"]);
  });

  it("ticking the prerequisite again leaves the dependents unticked", () => {
    const off = toggle(NO_TICKS, "match", false, CHANGES);
    // The server no longer lists the dependents.
    const on = toggle(off, "match", true, [change("match", [], { ticked: false }), change("title")]);
    expect(untickedFor(on)).toEqual(["cover", "sidecar"]);
    expect(untickedFor(toggle(on, "cover", true, CHANGES))).toEqual(["sidecar"]);
  });

  it("a dependent cannot be ticked while its prerequisite is not", () => {
    const off: Ticks = new Set(["match", "cover"]);
    expect(untickedFor(toggle(off, "cover", true, CHANGES))).toEqual(["cover", "match"]);
  });

  it("another edition starts from its own ticks", () => {
    expect(untickedFor(NO_TICKS)).toEqual([]);
  });

  it("says what went and what it needed", () => {
    const removed: RemovedChange[] = [
      { id: "cover", needed: "match", kind: "cover", field: null, file: null },
      { id: "t", needed: "match", kind: "tag", field: "album_artist", file: null },
    ];
    expect(removedSentence(removed, [change("match", [], { kind: "match", field: null })])).toEqual([
      "Removed the artwork: it needs the catalog match.",
      "Removed the album artist tag: it needs the catalog match.",
    ]);
  });
});
