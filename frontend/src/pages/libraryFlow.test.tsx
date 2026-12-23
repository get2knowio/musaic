/**
 * Library browsing (#326): Library resumes the last browsing state; All
 * albums is a true reset (no collection, no search, no open inspector; sort
 * and tiles/list kept) from any page; the collections are nested under
 * Library with their names and counts; empty results offer Clear search,
 * Clear filter and Show all albums; an album opened from a Review list says
 * where closing leads ("Back to Track gaps") and returns to that list's
 * filter, row (marked and focused) and scroll position, while a direct
 * album link closes to the Library.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Link, MemoryRouter, Route, Routes, useLocation } from "react-router-dom";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import LibraryPage from "@/pages/Library";
import ReviewPage from "@/pages/Review";
import Sidebar from "@/components/Sidebar";
import { snapshotOf } from "@/test/reviewSnapshot";
import { useTrackLibraryUrl } from "@/hooks/useRememberedLibraryUrl";
import {
  allAlbumsUrl,
  clearFilterUrl,
  clearSearchUrl,
  collectionName,
  collectionOf,
  collectionUrl,
} from "@/lib/libraryLinks";
import { reviewViewName } from "@/lib/reviewLinks";
import { noteScanStarting, requestScanFollow, resetScanActivity } from "@/lib/scanActivity";
import { makeAlbum } from "@/test/fixtures";
import { MockEventSource } from "@/test/setup";
import type { Album, AppConfig, CheckSummary, Finding } from "@/lib/types";

const ALBUMS: Album[] = [
  makeAlbum({ id: "a1", title: "First Album" }),
  makeAlbum({ id: "a2", title: "Second Album", has_embedded_cover: false, cover_file: null }),
  makeAlbum({ id: "a3", title: "Third Album", is_compilation: true }),
  makeAlbum({ id: "a4", title: "Fourth Album", missing_since: "2026-01-02T00:00:00Z" }),
];

const CHECKS: CheckSummary[] = [
  {
    meta: {
      id: "track-gaps",
      label: "Track gaps",
      description: "",
      category: "metadata",
      cost: "cheap",
      runs_during_scan: true,
      fix_kind: "none",
      bulk_action_label: null,
    },
    open_count: 2,
    last_run: null,
  },
];

const finding = (id: number, album: string): Finding => ({
  id,
  check_id: "track-gaps",
  album_id: album,
  severity: "warn",
  summary: `gap ${id}`,
  detail: null,
  first_seen_at: "2026-01-01T00:00:00Z",
  last_seen_at: "2026-01-01T00:00:00Z",
  resolved_at: null,
  ignored_at: null,
  ignored_reason: null,
});

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
}

beforeEach(() => {
  sessionStorage.clear();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      if (String(url).startsWith("/api/albums?") || url === "/api/albums") {
        return json({ albums: ALBUMS, count: ALBUMS.length, library_dir: "/music", scanned_at: null });
      }
      return json({ detail: "not found" }, 404);
    }),
  );
});
afterEach(() => {
  vi.unstubAllGlobals();
});

function client(): QueryClient {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["config"], { library_dir: "/music", exists: true } as AppConfig);
  qc.setQueryData(["jobs"], []);
  qc.setQueryData(["review"], snapshotOf({ findings: [finding(1, "a1"), finding(2, "a2")], albums: ALBUMS }));
  qc.setQueryData(["checks"], CHECKS);
  qc.setQueryData(["findings"], [finding(1, "a1"), finding(2, "a2")]);
  qc.setQueryData(["albums-snapshot"], ALBUMS);
  return qc;
}

function Where() {
  const l = useLocation();
  return <div data-testid="where">{l.pathname + l.search}</div>;
}

function Shell() {
  useTrackLibraryUrl();
  return (
    <>
      <Sidebar />
      <Where />
      <main>
        <Routes>
          <Route path="/library" element={<LibraryPage />}>
            <Route path=":albumId" element={null} />
          </Route>
          <Route path="/review" element={<ReviewPage />} />
          <Route path="/settings" element={<Link to="/library/a2">open from settings</Link>} />
        </Routes>
      </main>
    </>
  );
}

function renderAt(url: string) {
  return render(
    <QueryClientProvider client={client()}>
      <MemoryRouter initialEntries={[url]}>
        <Shell />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const where = () => screen.getByTestId("where").textContent;
const collections = () => screen.getByRole("list", { name: "Library collections" });
const collection = (name: RegExp) => within(collections()).getByRole("link", { name });
const panel = () => screen.queryByRole("complementary");
/** The Library has its albums (they arrive from the scan stream's first load). */
const loaded = () => waitFor(() => expect(document.querySelectorAll("main [data-album-id]").length).toBeGreaterThan(0));
/** The no-results message and its actions. */
const emptyState = (title: string) => screen.getByRole("heading", { name: title }).parentElement!;

describe("library links", () => {
  it("All albums keeps only the sort and the view", () => {
    expect(allAlbumsUrl("/library/a1?filter=missing&q=abc&sort=year-desc&view=list")).toBe(
      "/library?sort=year-desc&view=list",
    );
    expect(allAlbumsUrl()).toBe("/library");
  });

  it("a collection keeps the search and preferences and closes the inspector", () => {
    expect(collectionUrl("missing-art", "/library/a1?q=abc&view=list")).toBe(
      "/library?q=abc&view=list&filter=missing-art",
    );
    expect(collectionUrl("all", "/library?filter=missing&q=x&sort=title-asc")).toBe("/library?sort=title-asc");
  });

  it("clear search and clear filter each drop one thing", () => {
    expect(clearSearchUrl("/library?filter=missing&q=x&view=list")).toBe("/library?filter=missing&view=list");
    expect(clearFilterUrl("/library?filter=missing&q=x&view=list")).toBe("/library?q=x&view=list");
  });

  it("names the collections explicitly", () => {
    expect(["all", "missing-art", "missing", "compilations"].map((c) => collectionName(c as never))).toEqual([
      "All albums",
      "Missing artwork",
      "Missing folders",
      "Compilations",
    ]);
    expect(collectionOf("/library?filter=missing")).toBe("missing");
    expect(collectionOf("?filter=bogus")).toBe("all");
  });

  it("names a Review view for its return link", () => {
    const label = (id: string) => (id === "track-gaps" ? "Track gaps" : id);
    expect(reviewViewName("?check=track-gaps&album=a1", label)).toBe("Track gaps");
    expect(reviewViewName("?kind=failed", label)).toBe("Failed research");
    expect(reviewViewName("?show=ignored", label)).toBe("Ignored findings");
    expect(reviewViewName("", label)).toBeNull();
  });
});

describe("collections in the Sidebar", () => {
  it("are nested under Library, named, counted in albums, and the current one is marked", async () => {
    renderAt("/library?filter=missing");
    await loaded();
    const rows = within(collections())
      .getAllByRole("link")
      .map((l) => l.textContent);
    expect(rows).toEqual([
      "All albums4 albums",
      "Missing artwork1 album",
      "Missing folders1 album",
      "Compilations1 album",
    ]);
    expect(collection(/Missing folders/)).toHaveAttribute("aria-current", "page");
    // The page header names the collection and its count too.
    expect(document.querySelector("[data-collection-name]")).toHaveTextContent("Missing folders");
    expect(document.querySelector("[data-collection-count]")).toHaveTextContent("1 of 4 albums");
  });
});

describe("All albums is a true reset", () => {
  it("clears the collection, the search and the open inspector; keeps sort and view", async () => {
    renderAt("/library/a2?filter=missing-art&q=second&sort=year-desc&view=list");
    await loaded();
    expect(panel()).not.toBeNull();
    fireEvent.click(collection(/All albums/));
    expect(where()).toBe("/library?sort=year-desc&view=list");
    expect(panel()).toBeNull();
    expect(document.querySelector("[data-collection-name]")).toHaveTextContent("All albums");
    await waitFor(() => expect(document.querySelectorAll("main [data-album-id]").length).toBe(4));
  });

  it("from another page as well", () => {
    renderAt("/library?filter=compilations&q=third&view=list");
    fireEvent.click(screen.getByRole("link", { name: /Review/ }));
    expect(where()).toBe("/review");
    fireEvent.click(collection(/All albums/));
    expect(where()).toBe("/library?view=list");
  });

  it("a collection keeps the search and closes the inspector", () => {
    renderAt("/library/a1?q=album&view=list");
    fireEvent.click(collection(/Compilations/));
    expect(where()).toBe("/library?q=album&view=list&filter=compilations");
  });
});

describe("Library resumes the last browsing state", () => {
  it("returns to the collection, search, open album and view it left", async () => {
    renderAt("/library/a3?filter=compilations&q=third&view=list");
    fireEvent.click(screen.getByRole("link", { name: /Review/ }));
    expect(where()).toBe("/review");
    fireEvent.click(screen.getByRole("link", { name: "Library" }));
    expect(where()).toBe("/library/a3?filter=compilations&q=third&view=list");
    await loaded();
    expect(panel()).not.toBeNull();
    // A return to the library, not an album opened from Review: closing
    // stays in the Library.
    expect(screen.queryByRole("button", { name: /^Back to/ })).toBeNull();
  });
});

describe("no results", () => {
  it("a search inside a collection offers Clear search, Clear filter and Show all albums", () => {
    renderAt("/library?filter=compilations&q=zzz&view=list");
    expect(screen.getByRole("heading", { name: 'Nothing in Compilations matches "zzz"' })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Clear search" }));
    expect(where()).toBe("/library?filter=compilations&view=list");
  });

  it("Clear filter keeps the search", async () => {
    renderAt("/library?filter=compilations&q=first");
    const empty = emptyState('Nothing in Compilations matches "first"');
    fireEvent.click(within(empty).getByRole("button", { name: "Clear filter" }));
    expect(where()).toBe("/library?q=first");
    await loaded();
    expect(screen.getAllByText("First Album").length).toBeGreaterThan(0);
  });

  it("a search alone offers Clear search and Show all albums, no Clear filter", () => {
    renderAt("/library?q=zzz&sort=title-asc");
    expect(screen.queryByRole("button", { name: "Clear filter" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show all albums" }));
    expect(where()).toBe("/library?sort=title-asc");
  });

  it("an empty collection offers Show all albums", () => {
    renderAt("/library?filter=needs-review");
    expect(screen.getByRole("heading", { name: "No albums in Jobs to review" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Clear search" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show all albums" }));
    expect(where()).toBe("/library");
  });
});

describe("returning from an album", () => {
  const scroller = () => document.querySelector('main div[tabindex="-1"]') as HTMLElement;
  const reviewRows = () => [...document.querySelectorAll<HTMLElement>("[data-review-row]")];

  it("opened from a filtered Review list: Back to Track gaps restores the filter, row, focus and scroll", async () => {
    renderAt("/review?check=track-gaps");
    scroller().scrollTop = 80;
    fireEvent.scroll(scroller());
    const second = reviewRows()[1];
    fireEvent.click(within(second).getByRole("link", { name: /Second Album/ }));
    expect(where()).toBe("/library/a2?from=review&finding=2");
    await loaded();
    expect(panel()).not.toBeNull();

    const back = await screen.findByRole("button", { name: "Back to Track gaps" });
    fireEvent.click(back);
    await waitFor(() => expect(where()).toBe("/review?check=track-gaps"));
    expect(screen.getByRole("heading", { name: "Track gaps" })).toBeTruthy();
    expect(scroller().scrollTop).toBe(80);
    const marked = reviewRows().filter((r) => r.dataset.current === "true");
    expect(marked.map((r) => r.dataset.reviewRow)).toEqual(["a2"]);
    await waitFor(() => expect(marked[0].contains(document.activeElement)).toBe(true));
  });

  it("goes back to Review for the album last open in the Library too", async () => {
    renderAt("/library/a2");
    await loaded();
    fireEvent.click(screen.getByRole("link", { name: /^Review/ }));
    fireEvent.click(within(reviewRows()[1]).getByRole("link", { name: /Second Album/ }));
    expect(where()).toBe("/library/a2?from=review&finding=2");
    fireEvent.click(await screen.findByRole("button", { name: "Back to Review" }));
    await waitFor(() => expect(where()).toBe("/review"));
  });

  it.each(["/review?show=ignored", "/review?check=track-gaps&ignored=1"])(
    "opened from an ignored finding in %s: Back returns focus to its title",
    async (from) => {
      const ignored = { ...finding(7, "a2"), summary: "An ignored gap", ignored_at: "2026-01-02T00:00:00Z" };
      const served = globalThis.fetch;
      vi.stubGlobal("fetch", (url: RequestInfo | URL, init?: RequestInit) =>
        String(url).startsWith("/api/checks/findings?include_ignored=true")
          ? Promise.resolve(json({ findings: [ignored] }))
          : served(url, init),
      );
      renderAt(from);
      const title = async () => {
        await screen.findByText("An ignored gap");
        return document.querySelector('a[href="/library/a2?finding=7"]')!;
      };
      fireEvent.click(await title());
      expect(where()).toBe("/library/a2?finding=7");
      fireEvent.click(await screen.findByRole("button", { name: /^Back to / }));
      await waitFor(() => expect(where()).toBe(from));
      await waitFor(async () => expect(document.activeElement).toBe(await title()));
    },
  );

  it("opened from All open: Back to Review", async () => {
    renderAt("/review");
    fireEvent.click(within(reviewRows()[0]).getByRole("link", { name: /First Album/ }));
    expect(await screen.findByRole("button", { name: "Back to Review" })).toBeTruthy();
  });

  it("opened from Settings: Back to Settings", async () => {
    renderAt("/settings");
    fireEvent.click(screen.getByRole("link", { name: "open from settings" }));
    fireEvent.click(await screen.findByRole("button", { name: "Back to Settings" }));
    expect(where()).toBe("/settings");
  });

  it("a direct album link has no return action and closes to the Library", async () => {
    renderAt("/library/a1?view=list");
    await loaded();
    expect(screen.queryByRole("button", { name: /^Back to/ })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Close album panel" }));
    expect(where()).toBe("/library?view=list");
  });
});

describe("an album opened at a finding", () => {
  beforeEach(() => localStorage.clear());
  const row = () => document.querySelector<HTMLElement>('[data-finding-id="2"]')!;

  it("opens a collapsed findings section, scrolls to the finding and focuses it", async () => {
    localStorage.setItem("mm.section.findings-a2", "0");
    const scrolled = vi.fn();
    Element.prototype.scrollIntoView = scrolled;
    renderAt("/library/a2?finding=2");
    await loaded();
    await waitFor(() => expect(document.activeElement).toBe(row()));
    expect(scrolled.mock.contexts).toContain(row());
    delete (Element.prototype as Partial<Element>).scrollIntoView;
  });

  it("shows an ignored finding in its own list, opened and focused", async () => {
    const ignored = { ...finding(7, "a2"), ignored_at: "2026-01-02T00:00:00Z" };
    const answer = vi.mocked(fetch).getMockImplementation()!;
    vi.mocked(fetch).mockImplementation(async (url, init) =>
      String(url) === "/api/checks/findings?album_id=a2&include_ignored=true"
        ? json({ findings: [finding(2, "a2"), ignored] })
        : answer(url, init),
    );
    renderAt("/library/a2?finding=7");
    await loaded();
    await waitFor(() => expect(document.activeElement).toBe(document.querySelector('[data-finding-id="7"]')));
    expect(document.querySelectorAll('[data-finding-id="2"]')).toHaveLength(1);
  });

  it("ignores a finding the album does not have, without a write", async () => {
    renderAt("/library/a2?finding=999");
    await loaded();
    await waitFor(() => expect(panel()).not.toBeNull());
    const writes = vi.mocked(fetch).mock.calls.filter(([, init]) => (init?.method ?? "GET") !== "GET");
    expect(writes).toEqual([]);
  });

  it("closing drops finding, and the remembered Library address does not keep it", async () => {
    renderAt("/library/a2?finding=2&view=list");
    await loaded();
    expect(sessionStorage.getItem("mm.library.lastUrl")).toBe("/library/a2?view=list");
    fireEvent.click(screen.getByRole("button", { name: "Close album panel" }));
    expect(where()).toBe("/library?view=list");
  });
});

/** Keeping one's place (spec 009, contracts/library-view-state.md). */
describe("keeping one's place", () => {
  let rowWidth = 0;
  class Observer {
    constructor(private cb: ResizeObserverCallback) {}
    observe(el: Element) {
      if (rowWidth) {
        this.cb([{ target: el, contentRect: { width: rowWidth } } as never], this as never);
      }
    }
    unobserve() {}
    disconnect() {}
  }

  beforeEach(() => {
    rowWidth = 0;
    resetScanActivity();
    vi.stubGlobal("ResizeObserver", Observer);
    // jsdom lays nothing out: give the list a height to scroll in.
    vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.querySelector("[data-album-id]") ? 2000 : 0;
    });
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(400);
  });
  afterEach(() => {
    vi.restoreAllMocks();
    resetScanActivity();
  });

  const list = () => screen.getByRole("region", { name: "Albums" });
  const entry = (id: string) => document.querySelector<HTMLElement>(`main [data-album-id="${id}"]`)!;
  const scrollTo = (top: number) => {
    list().scrollTop = top;
    fireEvent.scroll(list());
  };
  /** Enter on a link: a click with no pointer detail. */
  const enter = (el: HTMLElement) => {
    el.focus();
    fireEvent.click(el, { detail: 0 });
  };
  const escape = () =>
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  const FROM = "/library?filter=missing-art&q=album&sort=title-asc";

  it.each([
    ["tiles", FROM, 0],
    ["rows", `${FROM}&view=list`, 0],
    ["tiles under a covering panel", FROM, 500],
  ])("Enter then Escape leaves address, scroll and focus as they were (%s)", async (_n, url, width) => {
    rowWidth = width;
    renderAt(url);
    await loaded();
    scrollTo(120);
    enter(entry("a2"));
    await waitFor(() => expect(panel()).not.toBeNull());
    await waitFor(() =>
      expect(panel()!.contains(document.activeElement)).toBe(true),
    );
    escape();
    expect(panel()).toBeNull();
    expect(where()).toBe(url);
    expect(list().scrollTop).toBe(120);
    expect(document.activeElement).toBe(entry("a2"));
  });

  it.each(["Review", "Settings"])(
    "%s and back through the Sidebar restores address, album and scroll, never empty",
    async (other) => {
      renderAt("/library/a1?q=album");
      await loaded();
      scrollTo(150);
      fireEvent.click(screen.getByRole("link", { name: new RegExp(`^${other}`) }));
      expect(screen.queryByRole("region", { name: "Albums" })).toBeNull();
      fireEvent.click(screen.getByRole("link", { name: "Library" }));
      // At once, from what was already read.
      expect(entry("a1")).toBeTruthy();
      expect(where()).toBe("/library/a1?q=album");
      expect(panel()).not.toBeNull();
      expect(list().scrollTop).toBe(150);
    },
  );

  it("restores the scroll once the list has the height for it, not before", async () => {
    sessionStorage.setItem("mm.library.scroll.tiles", "300");
    const qc = client();
    qc.removeQueries({ queryKey: ["albums-snapshot"] });
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter initialEntries={["/library"]}>
          <Shell />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    // The empty list clamps to the top; that is not a position to keep.
    fireEvent.scroll(list());
    expect(sessionStorage.getItem("mm.library.scroll.tiles")).toBe("300");
    await loaded();
    await waitFor(() => expect(list().scrollTop).toBe(300));
  });

  it("a view last left at the top opens at the top, not at the other view's offset", async () => {
    sessionStorage.setItem("mm.library.scroll.list", "0");
    renderAt("/library");
    await loaded();
    scrollTo(120);
    fireEvent.click(screen.getByRole("button", { name: "List view" }));
    await waitFor(() => expect(where()).toBe("/library?view=list"));
    expect(list().scrollTop).toBe(0);
  });

  it("a list that got shorter than the position kept goes to its end, not its top", async () => {
    // 1600 is as far as the list goes; jsdom does not clamp what is set.
    sessionStorage.setItem("mm.library.scroll.tiles", "1700");
    renderAt("/library");
    await loaded();
    await waitFor(() => expect(list().scrollTop).toBe(1700));
  });

  it("coming back with an album open keeps the list's position; opening one from elsewhere shows its entry", async () => {
    const reveal = vi.fn();
    Element.prototype.scrollIntoView = reveal;
    const frames = () => act(() => new Promise<void>((r) => setTimeout(r, 50)));
    try {
      renderAt("/library/a1");
      await loaded();
      scrollTo(150);
      await frames();
      fireEvent.click(screen.getByRole("link", { name: /^Settings/ }));
      reveal.mockClear();
      fireEvent.click(screen.getByRole("link", { name: "Library" }));
      await frames();
      expect(where()).toBe("/library/a1");
      expect(reveal).not.toHaveBeenCalled();
      expect(list().scrollTop).toBe(150);

      fireEvent.click(screen.getByRole("link", { name: /^Settings/ }));
      fireEvent.click(screen.getByText("open from settings"));
      await frames();
      expect(reveal).toHaveBeenCalled();
    } finally {
      delete (Element.prototype as { scrollIntoView?: unknown }).scrollIntoView;
    }
  });

  it("an album opened from another page does not replace the list's position", async () => {
    renderAt("/library");
    await loaded();
    scrollTo(150);
    fireEvent.click(screen.getByRole("link", { name: /^Settings/ }));
    fireEvent.click(screen.getByText("open from settings"));
    await loaded();
    // Its entry is brought into view, far from where the list was left.
    scrollTo(900);
    fireEvent.click(screen.getByRole("button", { name: /^Back to/ }));
    await waitFor(() => expect(where()).toBe("/settings"));
    fireEvent.click(screen.getByRole("link", { name: "Library" }));
    await loaded();
    expect(where()).toBe("/library");
    expect(list().scrollTop).toBe(150);
  });

  it("an album filtered out closes to the list region", async () => {
    renderAt("/library/a1?q=nothing-matches");
    await waitFor(() => expect(panel()).not.toBeNull());
    const close = screen.getByRole("button", { name: "Close album panel" });
    close.focus();
    fireEvent.keyDown(close, { key: "Escape" });
    expect(panel()).toBeNull();
    expect(document.activeElement).toBe(list());
  });

  it("a snapshot replacement and a running scan disturb nothing", async () => {
    const qc = client();
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter initialEntries={["/library"]}>
          <Shell />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    await loaded();
    scrollTo(90);
    enter(entry("a2"));
    await waitFor(() => expect(panel()!.contains(document.activeElement)).toBe(true));
    const focused = document.activeElement;

    await act(async () => {
      qc.setQueryData(["albums-snapshot"], ALBUMS.map((a) => ({ ...a })));
    });
    await act(async () => {
      noteScanStarting();
      requestScanFollow();
    });
    const follow = () => MockEventSource.instances.find((e) => e.url === "/api/scan/follow")!;
    await waitFor(() => expect(follow()).toBeTruthy());
    await act(async () => {
      follow().emit("start", { total: 4 });
      follow().emit("album", { album: { ...ALBUMS[0] }, fresh: false, scanned: 1, total: 4 });
    });

    expect(panel()).not.toBeNull();
    expect(document.activeElement).toBe(focused);
    expect(list().scrollTop).toBe(90);
  });
});

describe("removing a Missing album", () => {
  it("leaves focus on the list, not on a tile that is about to go", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string, init?: RequestInit) => {
        if (init?.method === "DELETE") return json({ removed: true });
        if (url === "/api/scan/status") return json({ status: "idle" });
        if (url === "/api/research/work") return json({ items: [] });
        if (url === "/api/albums/a4") return json(ALBUMS.find((x) => x.id === "a4"));
        if (String(url).startsWith("/api/albums?") || url === "/api/albums") {
          return json({ albums: ALBUMS, count: ALBUMS.length, library_dir: "/music", scanned_at: null });
        }
        return json({ detail: "not found" }, 404);
      }),
    );
    renderAt("/library/a4");
    await loaded();
    fireEvent.click(await screen.findByRole("button", { name: "Remove from library…" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: /^Remove from library/ }));
    await waitFor(() => expect(panel()).toBeNull());
    await act(() => new Promise<void>((r) => setTimeout(r, 20)));
    // The snapshot has not been refetched: the tile is still there.
    expect(document.querySelector('[data-album-id="a4"]')).not.toBeNull();
    expect(document.activeElement).toBe(document.querySelector("[data-library-list]"));
  });
});
