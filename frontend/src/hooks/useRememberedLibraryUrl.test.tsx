/**
 * What the Sidebar's Library link resumes: the Library's own state, not an
 * album opened from another page.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, render } from "@testing-library/react";
import { MemoryRouter, useLocation, useNavigate, type NavigateFunction } from "react-router-dom";

import { albumOpenedFrom, useTrackLibraryUrl } from "@/hooks/useRememberedLibraryUrl";

const router = {} as { navigate: NavigateFunction; at: ReturnType<typeof useLocation> };

function Shell() {
  useTrackLibraryUrl();
  Object.assign(router, { navigate: useNavigate(), at: useLocation() });
  return null;
}

const saved = () => sessionStorage.getItem("mm.library.lastUrl");
const go = (to: string | number, options?: { replace?: boolean }) =>
  act(async () => {
    await (typeof to === "number" ? router.navigate(to) : router.navigate(to, options));
  });

beforeEach(() => sessionStorage.clear());
afterEach(() => sessionStorage.clear());

function start(url: string) {
  render(
    <MemoryRouter initialEntries={[url]}>
      <Shell />
    </MemoryRouter>,
  );
}

describe("the remembered Library address", () => {
  it.each(["/review?check=track-gaps", "/settings", "/review?kind=failed"])(
    "is not replaced by an album opened from %s, or swapped to from there",
    async (origin) => {
      start("/library?q=mine&view=list");
      await go(origin);
      await go("/library/a9?finding=3");
      expect(saved()).toBe("/library?q=mine&view=list");
      await go("/library/a8", { replace: true });
      expect(saved()).toBe("/library?q=mine&view=list");
      // Closing still returns to the page it was opened from.
      expect(albumOpenedFrom(router.at.key)).toBe(origin);
      await go(-1);
      expect(router.at.pathname + router.at.search).toBe(origin);
    },
  );

  it("follows an album opened in the Library, without its finding", async () => {
    start("/library?q=mine");
    await go("/library/a1?q=mine&finding=4");
    expect(saved()).toBe("/library/a1?q=mine");
    await go("/library/a2?q=mine", { replace: true });
    expect(saved()).toBe("/library/a2?q=mine");
  });
});
