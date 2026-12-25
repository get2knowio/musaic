/** Links to one finding carry it with its check and its album. */
import { describe, expect, it } from "vitest";

import { albumFromReviewUrl, findingUrl, reviewUrl, reviewViewName } from "@/lib/reviewLinks";

describe("finding links", () => {
  it("names a finding", () => {
    expect(reviewUrl({ finding: 7 })).toBe("/review?finding=7");
  });

  it("carries the check, the album and the finding together", () => {
    expect(findingUrl({ id: 7, check_id: "track-gaps", album_id: "a1" })).toBe(
      "/review?check=track-gaps&album=a1&finding=7",
    );
  });

  it("leaves the album out for a finding that has none", () => {
    expect(findingUrl({ id: 7, check_id: "track-gaps", album_id: null })).toBe("/review?check=track-gaps&finding=7");
  });

  it("encodes what it carries", () => {
    expect(findingUrl({ id: 7, check_id: "a b", album_id: "x&y=1" })).toBe(
      "/review?check=a+b&album=x%26y%3D1&finding=7",
    );
  });
});

describe("Review's addresses of an album", () => {
  it("says it was opened from Review, at the finding or the request named", () => {
    expect(albumFromReviewUrl("a 1")).toBe("/library/a%201?from=review");
    expect(albumFromReviewUrl("a1", { finding: 7 })).toBe("/library/a1?from=review&finding=7");
    expect(albumFromReviewUrl("a1", { job: "g1" })).toBe("/library/a1?from=review&job=g1");
  });

  it("names the approvals filter", () => {
    expect(reviewUrl({ kind: "approvals" })).toBe("/review?kind=approvals");
    expect(reviewViewName("?kind=approvals", (id) => id)).toBe("Assistant requests");
    expect(reviewViewName("?kind=proposed", (id) => id)).toBe("Suggestions");
  });
});

describe("addresses limited to a scan", () => {
  it("keeps the scan beside a check, a kind and an album", () => {
    expect(reviewUrl({ scan: "s1" })).toBe("/review?scan=s1");
    expect(reviewUrl({ scan: "s1", check: "covers", album: "a" })).toBe("/review?check=covers&album=a&scan=s1");
    expect(reviewUrl({ scan: "s1", kind: "failed" })).toBe("/review?kind=failed&scan=s1");
  });

  it("names the way back after the scan", () => {
    const search = reviewUrl({ scan: "s1", check: "covers" }).slice("/review".length);
    expect(reviewViewName(search, (id) => id, () => "3 May")).toBe("New in the scan of 3 May");
    expect(reviewViewName(search, (id) => id)).toBe("New albums of a scan");
  });
});
