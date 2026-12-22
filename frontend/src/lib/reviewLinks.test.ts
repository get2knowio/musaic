/** Links to one finding carry it with its check and its album. */
import { describe, expect, it } from "vitest";

import { findingUrl, reviewUrl } from "@/lib/reviewLinks";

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
