/**
 * Every health check has a statement of what fixing it does, and each
 * sentence names what contracts/consequence-statements.md requires. The
 * check ids are read from the backend's sources, so a new check cannot ship
 * without a row.
 */
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

import { consequenceFor, CONSEQUENCES } from "@/lib/fixConsequences";

// Vitest runs from frontend/.
const CHECKS_DIR = join(process.cwd(), "../rust/crates/musaic-checks/src/checks");

const backendChecks = readdirSync(CHECKS_DIR)
  .filter((f) => f.endsWith(".rs"))
  .flatMap((f) => [...readFileSync(join(CHECKS_DIR, f), "utf8").matchAll(/CheckMeta \{\s*id: "([a-z-]+)"/g)])
  .map((m) => m[1]!)
  .sort();

describe("the statement table", () => {
  it("has a row for every check the backend declares, and no other", () => {
    expect(backendChecks).toHaveLength(8);
    expect(Object.keys(CONSEQUENCES).sort()).toEqual(backendChecks);
    for (const id of backendChecks) expect(consequenceFor(id)!.check).toBe(id);
  });

  it("has no row for an unknown check", () => {
    expect(consequenceFor("nope")).toBeNull();
    expect(consequenceFor("toString")).toBeNull();
  });

  it("can send to an assistant for exactly the four research-capable checks", () => {
    expect(backendChecks.filter((id) => consequenceFor(id)!.canDelegate)).toEqual([
      "no-cover-art",
      "tags-out-of-sync",
      "track-gaps",
      "unidentified-album",
    ]);
  });

  it.each<[string, string[], RegExp[]]>([
    ["tags-out-of-sync", ["tags", "sort-tags"], [/album/i, /sort/i, /track tags/i, /written/i]],
    [
      "track-gaps",
      ["track-numbers", "renames"],
      [/track numbers/i, /written/i, /file names that include the number/i, /renamed/i, /catalog match can be saved/i],
    ],
    [
      "no-cover-art",
      ["embedded-cover", "cover-sidecar"],
      [/embedded in every track/i, /cover file/i, /catalog match can be saved/i],
    ],
    ["unidentified-album", ["none"], [/no file is changed/i, /catalog match is saved/i]],
    ["inconsistent-artist-sort", ["sort-tags"], [/sort name/i, /written/i]],
    ["filename-mismatch", ["renames"], [/preview/i]],
    ["duplicate-tracks", ["renames"], [/preview/i]],
    ["multi-disc-layout", ["renames", "tags"], [/preview/i]],
  ])("%s states its file effects", (id, effects, patterns) => {
    const row = consequenceFor(id)!;
    expect(row.fileEffects).toEqual(effects);
    for (const sentence of [row.single, row.bulk]) {
      for (const p of patterns) expect(sentence).toMatch(p);
    }
  });

  it("artist sort says which albums a bulk run writes and which it leaves", () => {
    const row = consequenceFor("inconsistent-artist-sort")!;
    expect(row.single).toMatch(/every album listed/i);
    expect(row.bulk).toMatch(/exactly one sort name/i);
    expect(row.bulk).toMatch(/others are left/i);
  });

  it("marks the three checks whose own preview dialog states the change", () => {
    expect(backendChecks.filter((id) => consequenceFor(id)!.ownPreview)).toEqual([
      "duplicate-tracks",
      "filename-mismatch",
      "multi-disc-layout",
    ]);
  });
});
