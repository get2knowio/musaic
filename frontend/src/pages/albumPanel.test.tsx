/**
 * The album panel docked beside the library grid (#190): opening an album
 * pushes a history entry, swapping albums replaces it; closing goes back to
 * the page the album was opened from, else to the library; Esc closes only
 * from inside the panel; focus moves to the panel on keyboard opens and back
 * to the tile on close; F6 moves between grid and panel; the resize handle
 * is a keyboard-operable separator.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Link, MemoryRouter, Route, Routes, useLocation, useNavigationType } from "react-router-dom";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));
vi.mock("@/lib/sse", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/sse")>()),
  postSse: vi.fn(),
}));

/** ResizeObserver stand-in: every observed element reports `rowWidth`. */
const observers = new Set<{ cb: ResizeObserverCallback; els: Element[] }>();
class FakeResizeObserver {
  private entry: { cb: ResizeObserverCallback; els: Element[] };
  constructor(cb: ResizeObserverCallback) {
    this.entry = { cb, els: [] };
    observers.add(this.entry);
  }
  observe(el: Element) {
    this.entry.els.push(el);
  }
  unobserve() {}
  disconnect() {
    observers.delete(this.entry);
  }
}
/** Pretend the row the panel docks in is now `width` px wide. */
function setRowWidth(width: number) {
  act(() => {
    for (const o of observers) {
      o.cb(
        o.els.map((target) => ({ target, contentRect: { width } }) as unknown as ResizeObserverEntry),
        o as unknown as ResizeObserver,
      );
    }
  });
}

import LibraryPage from "@/pages/Library";
import { useTrackLibraryUrl } from "@/hooks/useRememberedLibraryUrl";
import { useLibraryEventsStream } from "@/hooks/useLibraryEventsStream";
import { postSse } from "@/lib/sse";
import { resetApplyRegistryForTests, startApply } from "@/lib/applyRegistry";
import { makeAlbum } from "@/test/fixtures";
import type { Album, AppConfig } from "@/lib/types";

const ALBUMS: Album[] = [
  makeAlbum({ id: "a1", title: "First Album", dir_name: "Artist - First Album [FLAC]" }),
  makeAlbum({ id: "a2", title: "Second Album", dir_name: "Artist - Second Album [FLAC]" }),
];

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
}

beforeEach(() => {
  observers.clear();
  resetApplyRegistryForTests();
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  sessionStorage.clear();
  try { window.localStorage?.clear(); } catch { /* unavailable under some Node versions */ }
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
  qc.setQueryData(["albums-snapshot"], ALBUMS);
  return qc;
}

/** Shows where the router is, how it got there, and the entry's state. */
function Probe() {
  const location = useLocation();
  const type = useNavigationType();
  return (
    <div data-testid="probe">
      {`${type} ${location.pathname}${location.search} ${JSON.stringify(location.state ?? null)}`}
    </div>
  );
}

function Shell() {
  useTrackLibraryUrl();
  return (
    <>
      <Probe />
      <main>
        <Routes>
          <Route path="/library" element={<LibraryPage />}>
            <Route path=":albumId" element={null} />
          </Route>
          <Route
            path="/health"
            element={<Link to="/library/a1">open from health</Link>}
          />
        </Routes>
      </main>
    </>
  );
}

function renderAt(entry: string | { pathname: string; search?: string; state?: unknown }) {
  return render(
    <QueryClientProvider client={client()}>
      <MemoryRouter initialEntries={[entry]}>
        <Shell />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const probe = () => screen.getByTestId("probe").textContent;
const tile = (id: string) =>
  document.querySelector<HTMLElement>(`main [data-album-id="${id}"]`)!;
const panel = () => screen.queryByRole("complementary");
const mouseClick = (el: HTMLElement) => fireEvent.click(el, { detail: 1 });
/** A click synthesised from Enter on a link carries detail 0. */
const keyboardClick = (el: HTMLElement) => fireEvent.click(el, { detail: 0 });

async function tilesReady() {
  await waitFor(() => expect(tile("a1")).toBeTruthy());
}

describe("album panel routing", () => {
  it("pushes when opening, replaces when swapping, and keeps location.state", async () => {
    renderAt({ pathname: "/library", search: "?q=album", state: { from: "x" } });
    await tilesReady();

    mouseClick(tile("a1"));
    expect(probe()).toBe('PUSH /library/a1?q=album {"from":"x"}');
    expect(panel()).toHaveAccessibleName("First Album");

    mouseClick(tile("a2"));
    expect(probe()).toBe('REPLACE /library/a2?q=album {"from":"x"}');
    expect(panel()).toHaveAccessibleName("Second Album");
  });

  it("closes to the library with the filters when opened from the grid", async () => {
    renderAt("/library?q=album");
    await tilesReady();
    mouseClick(tile("a1"));
    fireEvent.click(screen.getByRole("button", { name: "Close album panel" }));
    expect(probe()).toBe("PUSH /library?q=album null");
    expect(panel()).toBeNull();
  });

  it("closes back to the page the album was opened from, after swapping albums", async () => {
    renderAt("/health");
    fireEvent.click(screen.getByText("open from health"));
    await waitFor(() => expect(panel()).toHaveAccessibleName("First Album"));

    mouseClick(tile("a2"));
    expect(probe()).toMatch(/^REPLACE \/library\/a2/);

    fireEvent.click(screen.getByRole("button", { name: "Close album panel" }));
    await waitFor(() => expect(probe()).toBe("POP /health null"));
    // Leaving the page: focus goes to <main>, not to a vanished tile.
    expect(document.activeElement).toBe(document.querySelector("main"));
  });

  it("a deep link with no origin closes to the library", async () => {
    renderAt("/library/a2");
    await waitFor(() => expect(panel()).toHaveAccessibleName("Second Album"));
    fireEvent.click(screen.getByRole("button", { name: "Close album panel" }));
    expect(probe()).toBe("PUSH /library null");
  });

  it("marks the open album's tile as current", async () => {
    renderAt("/library/a1");
    await tilesReady();
    expect(tile("a1")).toHaveAttribute("aria-current", "true");
    expect(tile("a2")).not.toHaveAttribute("aria-current");
  });
});

describe("album panel keyboard and focus", () => {
  it("Esc closes only when focus is inside the panel", async () => {
    renderAt("/library");
    await tilesReady();
    mouseClick(tile("a1"));

    tile("a1").focus();
    fireEvent.keyDown(tile("a1"), { key: "Escape" });
    expect(panel()).not.toBeNull();

    const close = screen.getByRole("button", { name: "Close album panel" });
    close.focus();
    fireEvent.keyDown(close, { key: "Escape" });
    expect(panel()).toBeNull();
    expect(document.activeElement).toBe(tile("a1"));
  });

  it("Esc already used by something inside (a menu, a dialog) does not close", async () => {
    renderAt("/library/a1");
    await waitFor(() => expect(panel()).not.toBeNull());
    // What Radix's dismissable layers do: handle Esc on the document in
    // the capture phase and mark it handled.
    const consume = (e: KeyboardEvent) => e.preventDefault();
    document.addEventListener("keydown", consume, true);
    try {
      const close = screen.getByRole("button", { name: "Close album panel" });
      fireEvent.keyDown(close, { key: "Escape" });
      expect(panel()).not.toBeNull();
    } finally {
      document.removeEventListener("keydown", consume, true);
    }
  });

  it("a keyboard open focuses the heading; a mouse open leaves focus alone", async () => {
    renderAt("/library");
    await tilesReady();

    tile("a1").focus();
    mouseClick(tile("a1"));
    expect(document.activeElement).toBe(tile("a1"));

    keyboardClick(tile("a2"));
    await waitFor(() =>
      expect(document.activeElement).toBe(within(panel()!).getByRole("heading", { name: "Second Album" })),
    );

    // Enter on the tile of the album already shown also lands in the panel.
    tile("a2").focus();
    keyboardClick(tile("a2"));
    expect(document.activeElement).toBe(within(panel()!).getByRole("heading", { name: "Second Album" }));
  });

  it("F6 moves focus between the grid and the panel", async () => {
    renderAt("/library");
    await tilesReady();
    mouseClick(tile("a2"));
    tile("a1").focus();

    fireEvent.keyDown(window, { key: "F6" });
    expect(document.activeElement).toBe(within(panel()!).getByRole("heading"));

    fireEvent.keyDown(window, { key: "F6" });
    expect(document.activeElement).toBe(tile("a2"));
  });

  it("the resize handle is a keyboard-operable separator", async () => {
    renderAt("/library/a1");
    await waitFor(() => expect(panel()).not.toBeNull());
    const sep = screen.getByRole("separator", { name: "Resize album panel" });
    expect(sep).toHaveAttribute("tabindex", "0");
    expect(sep).toHaveAttribute("aria-valuenow", "480");
    expect(sep).toHaveAttribute("aria-valuemin", "360");
    const max = Number(sep.getAttribute("aria-valuemax"));
    expect(max).toBeGreaterThan(480);

    fireEvent.keyDown(sep, { key: "ArrowLeft" });
    expect(sep).toHaveAttribute("aria-valuenow", "496");
    fireEvent.keyDown(sep, { key: "ArrowRight" });
    fireEvent.keyDown(sep, { key: "ArrowRight" });
    expect(sep).toHaveAttribute("aria-valuenow", "464");
    fireEvent.keyDown(sep, { key: "Home" });
    expect(sep).toHaveAttribute("aria-valuenow", "360");
    fireEvent.keyDown(sep, { key: "End" });
    expect(sep).toHaveAttribute("aria-valuenow", String(max));
    // Arrow keys on the handle are not an Esc; the panel stays.
    expect(panel()).not.toBeNull();

    fireEvent.doubleClick(sep);
    expect(sep).toHaveAttribute("aria-valuenow", "480");
    expect(panel()).toHaveStyle({ width: "480px" });
  });

  it("the panel is not modal: the grid stays reachable", async () => {
    renderAt("/library/a1");
    await waitFor(() => expect(panel()).not.toBeNull());
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(tile("a2").closest("[aria-hidden='true']")).toBeNull();
    await act(async () => {});
  });
});

describe("album panel at narrow widths", () => {
  const grid = () => tile("a1").closest<HTMLElement>("[tabindex='-1']")!;
  const separator = () => screen.queryByRole("separator", { name: "Resize album panel" });

  it("docks beside the grid when both minimums fit, and the grid keeps 320 px", async () => {
    renderAt("/library/a1");
    await tilesReady();
    setRowWidth(1000);
    expect(panel()).not.toHaveAttribute("data-fills-row");
    expect(separator()).toHaveAttribute("aria-valuemax", "680");
    expect(grid()).not.toHaveAttribute("inert");
  });

  it("covers the row when it cannot fit 320 + 360 px; closing brings the grid back as it was", async () => {
    renderAt("/library");
    await tilesReady();
    setRowWidth(600);
    grid().scrollTop = 123;
    mouseClick(tile("a2"));

    expect(panel()).toHaveAttribute("data-fills-row");
    expect(panel()!.style.width).toBe("");
    expect(separator()).toBeNull();
    // Hidden, not unmounted: the tiles and the scroll position stay.
    expect(grid()).toHaveAttribute("inert");
    expect(tile("a2")).toHaveAttribute("aria-current", "true");
    expect(grid().scrollTop).toBe(123);
    // Even a mouse open moves focus in: the tile it was on is now inert.
    expect(document.activeElement).toBe(within(panel()!).getByRole("heading"));

    // F6 has nothing to move to.
    const close = screen.getByRole("button", { name: "Close album panel" });
    close.focus();
    fireEvent.keyDown(window, { key: "F6" });
    expect(document.activeElement).toBe(close);

    fireEvent.click(close);
    expect(panel()).toBeNull();
    expect(grid()).not.toHaveAttribute("inert");
    expect(grid().scrollTop).toBe(123);
    expect(document.activeElement).toBe(tile("a2"));
  });

  it("switches modes on resize without losing the album or its apply progress", async () => {
    vi.mocked(postSse).mockImplementation(async (_url, _body, events) => {
      events.start?.({ file_count: 2 });
      await new Promise(() => {}); // still writing
    });
    renderAt("/library/a1");
    await tilesReady();
    setRowWidth(1000);
    act(() => {
      void startApply("a1", { suggestions: {} } as never);
    });
    await screen.findByText(/Writing FLAC tags/);
    const aside = panel();

    tile("a2").focus();
    setRowWidth(600);
    expect(panel()).toBe(aside);
    // The grid went inert under the panel; focus moved off it.
    expect(document.activeElement).toBe(within(panel()!).getByRole("heading"));
    expect(panel()).toHaveAttribute("data-fills-row");
    expect(panel()).toHaveAccessibleName("First Album");
    expect(screen.getByText(/Writing FLAC tags/)).toBeInTheDocument();

    setRowWidth(1000);
    expect(panel()).toBe(aside);
    expect(panel()).not.toHaveAttribute("data-fills-row");
    expect(separator()).not.toBeNull();
    expect(screen.getByText(/Writing FLAC tags/)).toBeInTheDocument();
  });
});

/**
 * Opening, switching and closing albums only reads what is held
 * (specs/009-music-folder-browse/contracts/album-panel-requests.md).
 */
describe("what opening an album requests", () => {
  const MANY = Array.from({ length: 100 }, (_, i) =>
    makeAlbum({ id: `m${i}`, title: `Album ${i}`, dir_name: `Artist - Album ${i} [FLAC]` }),
  );
  /** Reads of stored data: the contract's table, and the My Tags reads. */
  const ALLOWED = [
    /^\/api\/albums(\?.*)?$/,
    /^\/api\/albums\/m\d+\/(tracks|cover|tags|resolution\/stored)(\?.*)?$/,
    /^\/api\/(tags|vocabulary|settings|config|prefs\/ui)(\/.*)?$/,
    /^\/api\/ai\/(jobs|queue)(\/state)?(\?.*)?$/,
    /^\/api\/(research|agent)\/.*$/,
    /^\/api\/checks(\/(findings|sweep))?(\?.*)?$/,
    /^\/api\/review$/,
  ];
  let requests: { method: string; url: string }[];
  let sources: FakeSource[];

  class FakeSource {
    listeners = new Map<string, ((e: MessageEvent) => void)[]>();
    constructor(public url: string) {
      sources.push(this);
    }
    addEventListener(name: string, fn: (e: MessageEvent) => void) {
      this.listeners.set(name, [...(this.listeners.get(name) ?? []), fn]);
    }
    removeEventListener() {}
    close() {}
    emit(name: string, data: unknown) {
      for (const fn of this.listeners.get(name) ?? []) fn({ data: JSON.stringify(data) } as MessageEvent);
    }
  }

  beforeEach(() => {
    requests = [];
    sources = [];
    vi.stubGlobal("EventSource", FakeSource);
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string, init?: RequestInit) => {
        requests.push({ method: init?.method ?? "GET", url: String(url) });
        const path = String(url).split("?")[0];
        if (path === "/api/albums") {
          return json({ albums: MANY, count: MANY.length, library_dir: "/music", scanned_at: null });
        }
        if (path.endsWith("/tracks")) return json({ album_id: path.split("/")[3], tracks: [] });
        if (path.endsWith("/resolution/stored")) return json(null);
        return json({ detail: "not found" }, 404);
      }),
    );
  });

  function Events() {
    useLibraryEventsStream();
    return null;
  }

  function renderMany() {
    const qc = client();
    qc.setQueryData(["albums-snapshot"], MANY);
    return render(
      <QueryClientProvider client={qc}>
        <MemoryRouter initialEntries={["/library"]}>
          <Events />
          <Shell />
        </MemoryRouter>
      </QueryClientProvider>,
    );
  }

  const settle = () => act(async () => void (await new Promise((r) => setTimeout(r, 20))));

  function expectReadsOnly() {
    for (const { method, url } of requests) {
      expect(`${method} ${url}`).toMatch(/^GET /);
      expect(url).not.toMatch(/\/resolution(\?|$)/);
      expect(ALLOWED.some((a) => a.test(url)), url).toBe(true);
    }
    expect(sources.map((s) => s.url)).not.toContain("/api/scan/stream");
  }

  it("is only reads, by mouse, by keyboard and after a library event", async () => {
    renderMany();
    await waitFor(() => expect(tile("m0")).toBeTruthy());
    mouseClick(tile("m0"));
    await settle();
    mouseClick(tile("m1"));
    await settle();
    keyboardClick(tile("m2"));
    await settle();
    fireEvent.keyDown(within(panel()!).getByRole("heading"), { key: "Escape" });
    await settle();
    keyboardClick(tile("m3"));
    await settle();
    for (const source of sources) {
      act(() => {
        source.emit("AlbumTagsChanged", { album_id: "m3" });
        source.emit("AlbumMbAnchorSet", { album_id: "m3" });
        source.emit("TrackFingerprinted", { album_id: "m3" });
      });
    }
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Close album panel" }));
    await settle();

    expect(requests.map((r) => r.url)).toContain("/api/albums/m3/resolution/stored");
    expectReadsOnly();
  });

  it("one activation of the lookup is exactly one request for the resolution", async () => {
    renderMany();
    await waitFor(() => expect(tile("m0")).toBeTruthy());
    mouseClick(tile("m0"));
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Look up this album" }));
    await settle();
    expect(requests.filter((r) => /\/resolution(\?|$)/.test(r.url))).toEqual([
      { method: "GET", url: "/api/albums/m0/resolution" },
    ]);
  });
});

describe("the album panel's body", () => {
  const track = {
    filename: "01.flac",
    tracknumber: "1",
    title: "One",
    artist: "",
    duration: 60,
    bpm: null,
    replaygain_track_gain: null,
    fingerprinted: true,
  };

  function renderWith(stored: unknown) {
    vi.stubGlobal("EventSource", class { addEventListener() {} removeEventListener() {} close() {} });
    const qc = client();
    qc.setQueryData(["tracks", "a1"], { album_id: "a1", tracks: [track] });
    qc.setQueryData(["album-resolution", "a1"], stored);
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter initialEntries={["/library/a1"]}>
          <Shell />
        </MemoryRouter>
      </QueryClientProvider>,
    );
  }

  it("shows the tracks first, then album info, the lookup, findings, My Tags and analysis", async () => {
    renderWith(null);
    await waitFor(() => expect(panel()).not.toBeNull());
    const text = panel()!.textContent!;
    const order = ["1 tracks", "Album info", "Look up this album", "My Tags", "Audio analysis"].map((t) =>
      text.indexOf(t),
    );
    expect(order.every((at) => at >= 0), text).toBe(true);
    expect(order).toEqual([...order].sort((a, b) => a - b));
  });

  it("marks no track as matched or unmatched when nothing is held", async () => {
    renderWith(null);
    await waitFor(() => expect(panel()).not.toBeNull());
    expect(within(panel()!).queryByTitle(/AcoustID/)).toBeNull();
    expect(within(panel()!).queryByText("Not identified")).toBeNull();
  });
});

/** An album opened from Review shows what there is to decide first. */
describe("decision first", () => {
  const finding = {
    id: 5,
    check_id: "track-gaps",
    album_id: "a1",
    severity: "warn" as const,
    summary: "Track 3 is missing",
    detail: null,
    first_seen_at: "2026-01-01T00:00:00Z",
    last_seen_at: "2026-01-01T00:00:00Z",
    resolved_at: null,
    ignored_at: null,
    ignored_reason: null,
  };
  const renderWith = (entry: string, work: unknown[] = []) => {
    const qc = client();
    qc.setQueryData(["findings"], [finding]);
    qc.setQueryData(["research", "work"], work);
    render(
      <QueryClientProvider client={qc}>
        <MemoryRouter initialEntries={[entry]}>
          <Shell />
        </MemoryRouter>
      </QueryClientProvider>,
    );
  };
  const before = (a: Element, b: Element) => !!(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING);
  const tracksHeading = () => within(panel()!).getByText("Tracks");

  it.each(["/library/a1?from=review", "/library/a1?job=g9"])(
    "%s puts the findings above the tracks and focuses their heading",
    async (entry) => {
      renderWith(entry);
      const heading = await screen.findByRole("heading", { name: "To decide" });
      expect(before(heading, tracksHeading())).toBe(true);
      expect(before(within(panel()!).getByText("Track 3 is missing"), tracksHeading())).toBe(true);
      await waitFor(() => expect(document.activeElement).toBe(heading));
    },
  );

  it("a named finding takes focus itself", async () => {
    renderWith("/library/a1?from=review&finding=5");
    await waitFor(() => expect(document.activeElement?.textContent).toContain("Track 3 is missing"));
    expect(before(within(panel()!).getByText("Track 3 is missing"), tracksHeading())).toBe(true);
  });

  it("from the Library the tracks come first, as before", async () => {
    renderWith("/library/a1");
    await waitFor(() => expect(within(panel()!).getByText("Track 3 is missing")).toBeTruthy());
    expect(screen.queryByRole("heading", { name: "To decide" })).toBeNull();
    expect(before(tracksHeading(), within(panel()!).getByText("Track 3 is missing"))).toBe(true);
  });

  it("another album opened from the list beside it is opened from the Library", async () => {
    renderWith("/library/a1?from=review&finding=5&q=album");
    await waitFor(() => expect(tile("a2")).toBeTruthy());
    expect(tile("a2").closest("a")!.getAttribute("href")).toBe("/library/a2?q=album");
  });

  it("an album without the named finding has no empty heading", async () => {
    renderWith("/library/a2?from=review&finding=5");
    await waitFor(() => expect(within(panel()!).getByText("Tracks")).toBeTruthy());
    await act(async () => {});
    expect(screen.queryByRole("heading", { name: "To decide" })).toBeNull();
  });

  it.each(["awaiting_review", "failed"])("shows a Fix all batch's %s request itself", async (state) => {
    renderWith("/library/a2?from=review", [{ workId: "w1", albumId: "a2", groupId: "g1", batchId: "b1", state }]);
    expect(await screen.findByRole("heading", { name: "To decide" })).toBeTruthy();
    const card = panel()!.querySelector('[data-job-id="g1"]')!;
    expect(before(card, tracksHeading())).toBe(true);
    expect(within(panel()!).queryByRole("link", { name: "View in Review" })).toBeNull();
  });

  it("closing drops from and job from the Library's address", async () => {
    renderWith("/library/a1?from=review&job=g1&q=album");
    await waitFor(() => expect(panel()).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Close album panel" }));
    expect(probe()).toBe("PUSH /library?q=album null");
  });
});
