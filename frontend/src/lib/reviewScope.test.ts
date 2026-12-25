/**
 * What a Review address may show and offer: every row of "What a view
 * offers" (contracts/review-address.md) and the rules of data-model.md.
 * A bulk action exists only for a whole check, nothing is stale while its
 * lists load, and a list that failed proves nothing.
 */
import { describe, expect, it } from "vitest";

import filterCases from "../../../rust/testdata/review-filter-cases.json";
import { matchingAlbums, researchOffer, scanLimit, selectedOffer } from "@/lib/reviewScope";
import type { ReviewSnapshot } from "@/lib/reviewSnapshot";
import type { ResearchFilter } from "@/lib/types";

import {
  bulkOffer,
  JOBS_LIST_LIMIT,
  reviewScope,
  type ReviewAddress,
  type ReviewLists,
  type ViewScope,
} from "@/lib/reviewScope";
import { FINDINGS_LIST_LIMIT } from "@/lib/sourceState";

const address = (over: Partial<ReviewAddress> = {}): ReviewAddress => ({
  show: null,
  kind: null,
  check: null,
  album: null,
  finding: null,
  job: null,
  ...over,
});

const lists = (over: Partial<ReviewLists> = {}): ReviewLists => ({
  checks: { state: "ok", data: ["covers", "gaps"] },
  albums: { state: "ok", data: ["present", "gone-from-disk"] },
  findings: {
    state: "ok",
    data: [{ id: 1, check_id: "covers", album_id: "present" }],
  },
  requests: { state: "ok", data: ["j1", "running"] },
  work: { state: "ok", data: ["batched"] },
  ...over,
});

const scope = (a: Partial<ReviewAddress>, l: Partial<ReviewLists> = {}) => reviewScope(address(a), lists(l));

describe("the kind of view", () => {
  it.each<[string, Partial<ReviewAddress>, ViewScope["kind"]]>([
    ["a check alone", { check: "covers" }, "whole-check"],
    ["a check and an album", { check: "covers", album: "present" }, "narrowed"],
    ["a check, an album and a finding", { check: "covers", album: "present", finding: "1" }, "narrowed"],
    ["a check and a finding", { check: "covers", finding: "1" }, "narrowed"],
    ["a check and a request", { check: "covers", job: "j1" }, "narrowed"],
    ["an album alone", { album: "present" }, "narrowed"],
    ["no parameter", {}, "all-open"],
    ["proposed changes", { kind: "proposed" }, "kind-list"],
    ["failed research", { kind: "failed" }, "kind-list"],
    ["approvals", { kind: "approvals" }, "kind-list"],
    ["failed research of an album", { kind: "failed", album: "present" }, "narrowed"],
    ["failed research at a request", { kind: "failed", job: "j1" }, "narrowed"],
    ["a request in progress", { job: "running" }, "narrowed"],
    ["a batched request, which has no card", { job: "batched" }, "narrowed"],
    ["ignored findings", { show: "ignored" }, "ignored"],
    ["ignored findings, whatever else is named", { show: "ignored", check: "nope" }, "ignored"],
  ])("%s", (_name, a, kind) => {
    const s = scope(a);
    expect(s.kind).toBe(kind);
    expect(s.stale).toEqual([]);
  });

  it("a Missing album is in the library, so it is not stale", () => {
    expect(scope({ album: "gone-from-disk" }).kind).toBe("narrowed");
  });
});

describe("loading and failed lists", () => {
  const pending = { state: "loading" as const, data: [] };
  const failed = { state: "unavailable" as const, data: [] };

  it.each<[string, Partial<ReviewAddress>, Partial<ReviewLists>]>([
    ["checks", { check: "nope" }, { checks: pending }],
    ["findings", { check: "covers" }, { findings: pending }],
    ["albums", { album: "nope" }, { albums: pending }],
    ["requests", { job: "nope" }, { requests: pending }],
    ["batched requests, for one with no card", { job: "nope" }, { work: pending }],
    ["findings, for a named finding", { finding: "999" }, { findings: pending }],
    ["one list, though another already disproves a name", { check: "nope", album: "present" }, { albums: pending }],
  ])("is loading, never stale, while %s load", (_name, a, l) => {
    const s = scope(a, l);
    expect(s.kind).toBe("loading");
    expect(s.stale).toEqual([]);
  });

  it.each<[string, Partial<ReviewAddress>, Partial<ReviewLists>]>([
    ["checks", { check: "nope" }, { checks: failed }],
    ["findings", { check: "covers" }, { findings: failed }],
    ["albums", { album: "nope" }, { albums: failed }],
    ["requests", { job: "nope" }, { requests: failed }],
    ["batched requests, for one with no card,", { job: "nope" }, { work: failed }],
    ["findings, shown as last loaded", { check: "covers" }, { findings: { state: "stale", data: [] } }],
  ])("is unavailable, not stale, when %s failed", (_name, a, l) => {
    const s = scope(a, l);
    expect(s.kind).toBe("unavailable");
    expect(s.stale).toEqual([]);
  });

  it("does not wait for a list the address does not need", () => {
    expect(scope({ check: "covers" }, { albums: pending, requests: failed }).kind).toBe("whole-check");
    expect(scope({}, { findings: pending }).kind).toBe("all-open");
    expect(scope({ job: "j1" }, { work: failed }).kind).toBe("narrowed");
  });
});

describe("stale links", () => {
  it.each<[string, Partial<ReviewAddress>, ViewScope["stale"]]>([
    ["a removed album", { album: "removed" }, ["album"]],
    ["a removed album under a check", { check: "covers", album: "removed" }, ["album"]],
    ["an unknown check", { check: "nope" }, ["check"]],
    ["a valid album with an unknown check names only the check", { check: "nope", album: "present" }, ["check"]],
    ["a finding that is not open", { finding: "999" }, ["finding"]],
    ["a finding id that is no number", { finding: "x" }, ["finding"]],
    ["a finding of another check", { check: "gaps", finding: "1" }, ["finding"]],
    ["a finding of another album", { album: "gone-from-disk", finding: "1" }, ["finding"]],
    ["an unknown request", { job: "expired" }, ["request"]],
    ["several unknown names", { check: "nope", album: "removed" }, ["album", "check"]],
  ])("%s", (_name, a, stale) => {
    const s = scope(a);
    expect(s.kind).toBe("stale");
    expect(s.stale).toEqual(stale);
  });

  it("does not call an absent finding stale when the findings list is capped", () => {
    const data = Array.from({ length: FINDINGS_LIST_LIMIT }, (_, i) => ({
      id: i + 1,
      check_id: "covers",
      album_id: "present",
    }));
    expect(scope({ finding: "20000" }, { findings: { state: "ok", data } }).kind).toBe("narrowed");
  });

  it("does not call an absent request stale when the request list is capped", () => {
    const data = Array.from({ length: JOBS_LIST_LIMIT }, (_, i) => `j${i}`);
    expect(scope({ job: "older" }, { requests: { state: "ok", data } }).kind).toBe("narrowed");
  });

  it("goes by whether the list was cut off where that is known, not by how many it holds", () => {
    const requests = Array.from({ length: JOBS_LIST_LIMIT + 1 }, (_, i) => `j${i}`);
    expect(scope({ job: "gone" }, { requests: { state: "ok", data: requests, cut: false } }).stale).toEqual(["request"]);
    expect(scope({ job: "older" }, { requests: { state: "ok", data: ["j1"], cut: true } }).stale).toEqual([]);
    const findings = Array.from({ length: FINDINGS_LIST_LIMIT }, (_, i) => ({ id: i + 1, check_id: "covers", album_id: "present" }));
    expect(scope({ finding: "20000" }, { findings: { state: "ok", data: findings, cut: false } }).stale).toEqual(["finding"]);
  });

  it("does not take many batched requests for a capped request list", () => {
    const data = Array.from({ length: JOBS_LIST_LIMIT }, (_, i) => `w${i}`);
    expect(scope({ job: "expired" }, { work: { state: "ok", data } }).stale).toEqual(["request"]);
  });
});

describe("the bulk offer", () => {
  const whole = scope({ check: "covers" });
  const input = { openCount: 60, label: "Find covers", hasStatement: true, rowsShown: 60 };

  it("offers the exact count of a whole check", () => {
    expect(bulkOffer(whole, input)).toEqual({ kind: "offer", count: 60, notShown: 0 });
  });

  it("says how many are not shown when fewer rows are listed", () => {
    expect(bulkOffer(whole, { ...input, rowsShown: 50 })).toEqual({ kind: "offer", count: 60, notShown: 10 });
  });

  it.each<[string, number | undefined]>([
    ["missing", undefined],
    ["at the list limit", FINDINGS_LIST_LIMIT],
  ])("is withheld, with its reason, when the count is %s", (_name, openCount) => {
    expect(bulkOffer(whole, { ...input, openCount })).toEqual({ kind: "withheld", reason: "count-unknown" });
  });

  it.each<[string, Partial<Parameters<typeof bulkOffer>[1]>]>([
    ["nothing is open", { openCount: 0 }],
    ["the check has no bulk action", { label: null }],
    ["the check has no statement of consequences", { hasStatement: false }],
  ])("is absent when %s", (_name, over) => {
    expect(bulkOffer(whole, { ...input, ...over })).toEqual({ kind: "none" });
  });

  it.each<[string, Partial<ReviewAddress>]>([
    ["an album filter", { check: "covers", album: "present" }],
    ["a named finding", { check: "covers", finding: "1" }],
    ["a named request", { check: "covers", job: "j1" }],
    ["a stale link", { check: "covers", album: "removed" }],
    ["All open", {}],
    ["ignored findings", { show: "ignored" }],
  ])("is absent under %s", (_name, a) => {
    expect(bulkOffer(scope(a), input)).toEqual({ kind: "none" });
  });

  it("is absent while loading or when a needed list failed", () => {
    for (const state of ["loading", "unavailable"] as const) {
      const s = scope({ check: "covers" }, { findings: { state, data: [] } });
      expect(bulkOffer(s, input)).toEqual({ kind: "none" });
    }
  });
});

/** The lists as Review builds them from the snapshot (spec 011). */
describe("over the snapshot's rows", () => {
  const group = [{ id: 9, check_id: "covers", album_id: "present" }];

  it("an album with nothing open is in the library, so a link to it is not stale", () => {
    expect(scope({ album: "gone-from-disk" }, { findings: { state: "ok", data: [] } }).stale).toEqual([]);
  });

  it("a finding about several albums is found under the member a link names", () => {
    expect(scope({ album: "present", finding: "9" }, { findings: { state: "ok", data: group } }).kind).toBe(
      "narrowed",
    );
  });

  it.each(["group-1", "work-1"])("job=%s names a batched request by its group or its work id", (job) => {
    const requests = { state: "ok" as const, data: ["work-1", "group-1"] };
    expect(scope({ job }, { requests }).stale).toEqual([]);
  });

  it("nothing is stale while a part of the snapshot is incomplete", () => {
    const s = scope({ finding: "999" }, { findings: { state: "unavailable", data: [] } });
    expect([s.kind, s.stale]).toEqual(["unavailable", []]);
  });
});

// The server's preview reads the same cases (musaic-app/tests/ops_review.rs).
describe("the albums a filter matches", () => {
  const file = filterCases as unknown as {
    snapshot: Pick<ReviewSnapshot, "albums" | "groups">;
    cases: { name: string; filter: ResearchFilter; newAlbums?: string[]; albums: string[] }[];
  };

  it.each(file.cases)("$name", ({ filter, newAlbums, albums }) => {
    const only = newAlbums ? new Set(newAlbums) : null;
    expect(matchingAlbums(file.snapshot.albums, file.snapshot.groups, filter, only)).toEqual(albums);
  });
});

describe("the research offer", () => {
  it("is for everything when unfiltered, however many are listed", () => {
    expect(researchOffer({ kind: "all" }, 0)).toEqual({
      label: "Research all unresolved albums",
      scope: { kind: "all" },
    });
  });

  it("names the matching albums of a filter, and offers none for an empty set", () => {
    const filter: ResearchFilter = { kind: "check", check: "no-cover-art" };
    expect(researchOffer(filter, 3)).toEqual({
      label: "Research the 3 matching albums",
      scope: { kind: "matching", filter },
    });
    expect(researchOffer(filter, 1)?.label).toBe("Research the 1 matching album");
    expect(researchOffer(filter, 0)).toBeNull();
    expect(researchOffer({ kind: "all", album: "a" }, 1)?.label).toBe("Research the 1 matching album");
    expect(researchOffer(null, 5)).toBeNull();
  });
});

describe("a view limited to a scan", () => {
  const limited = (
    a: Partial<ReviewAddress>,
    scan: ReviewLists["scan"],
    l: Partial<ReviewLists> = {},
  ) => reviewScope(address({ scan: "s1", ...a }), lists({ ...l, scan }));

  const listed = { state: "ok" as const, ids: ["present"] };

  it("is narrowed, so a whole-check action is never offered", () => {
    expect(limited({}, listed).kind).toBe("narrowed");
    expect(limited({ check: "covers" }, listed).kind).toBe("narrowed");
    expect(limited({ kind: "failed" }, listed).kind).toBe("narrowed");
  });

  it("keeps the scan with a check, an album and a finding", () => {
    expect(limited({ check: "covers", album: "present", finding: "1" }, listed)).toMatchObject({
      kind: "narrowed",
      scan: "s1",
    });
  });

  it("says so while its albums load", () => {
    expect(limited({}, { state: "loading", ids: [] }).kind).toBe("loading");
  });

  it("is stale when the scan is gone, and unavailable when it cannot be read", () => {
    expect(limited({}, { state: "gone", ids: [] })).toMatchObject({ kind: "stale", stale: ["scan"] });
    expect(limited({}, { state: "unavailable", ids: [] }).kind).toBe("unavailable");
  });

  it("never lists the whole set in any of those states", () => {
    const file = filterCases as unknown as { snapshot: Pick<ReviewSnapshot, "albums" | "groups"> };
    for (const state of ["loading", "gone", "unavailable"] as const) {
      const only = scanLimit("s1", { state, ids: ["tin-roof"] });
      expect(matchingAlbums(file.snapshot.albums, file.snapshot.groups, { kind: "all" }, only)).toEqual([]);
    }
    expect(scanLimit(null, undefined)).toBeNull();
    expect([...scanLimit("s1", listed)!]).toEqual(["present"]);
  });

  it("offers research for the listed albums, carrying the scan, never for everything", () => {
    expect(researchOffer({ kind: "all" }, 2, "s1")).toEqual({
      label: "Research the 2 matching albums",
      scope: { kind: "matching", filter: { kind: "all" }, scan: "s1" },
    });
    expect(researchOffer({ kind: "all" }, 0, "s1")).toBeNull();
    expect(selectedOffer(["a"], "s1")?.scope).toEqual({ kind: "selected", album_ids: ["a"], scan: "s1" });
  });
});
