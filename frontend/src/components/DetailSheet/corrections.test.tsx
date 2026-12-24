/**
 * The album panel's proposed corrections (#184, #183, #189; spec 014):
 * resolver data and a finished job's result become the same rows, which
 * write nothing. The stored match's open the album's changes dialog, a
 * finished result is decided in Review, and the hero's Cover control holds an
 * image and opens the same dialog. Request research is offered whatever the
 * assistant situation.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));
import AlbumPanel from "./index";
import { getAlbumChanges, resetAlbumChanges } from "@/lib/albumChanges";
import { makeAlbum, makeJob } from "@/test/fixtures";
import type { Album, AlbumResolution, AppConfig, Job, Track } from "@/lib/types";

const ANCHOR = "11111111-1111-1111-1111-111111111111";
const CAA = `https://coverartarchive.org/release-group/${ANCHOR}/front`;
const fact = (value: string, confidence = 0.95) => ({ value, source: "musicbrainz" as const, confidence });

const ALBUM: Album = makeAlbum({
  id: "a1",
  title: "So Much In Love",
  album_artist: "Artist",
  artist: "Artist",
  year: "2001",
  genre: "Rock",
  has_embedded_cover: true,
});
const NO_COVER: Album = { ...ALBUM, has_embedded_cover: false, cover_file: null };

const TRACKS: Track[] = [
  {
    filename: "01 - One.flac", tracknumber: "1", title: "One", artist: "Artist", duration: 200,
    bpm: null, replaygain_track_gain: null, replaygain_track_peak: null,
    replaygain_album_gain: null, replaygain_album_peak: null,
  },
];

function resolution(over: Partial<AlbumResolution> = {}): AlbumResolution {
  return {
    album_id: "a1",
    anchor: fact(ANCHOR),
    anchor_strategy: "cache",
    canonical_title: fact("Too Much Love"),
    canonical_album_artist: fact("Artist"),
    canonical_year: fact("2001"),
    canonical_album_artist_sort: null,
    canonical_genre: fact("soul", 0.55),
    cover_url: fact(CAA),
    tracks: [
      {
        filename: "01 - One.flac", recording_mbid: null, fingerprint_score: null, fingerprinted: false,
        canonical_title: fact("One!"), canonical_artist: fact("Artist"), canonical_tracknumber: fact("1"),
        canonical_duration_s: null,
      },
    ],
    unresolved_track_count: 0,
    notes: [],
    ...over,
  };
}

/** The job the synthesizer would write for the same resolver data. */
function finishedJob(over: Partial<Job> = {}): Job {
  return makeJob({
    id: "j1",
    album_id: "a1",
    job_type: "metadata",
    status: "completed",
    result: {
      metadata: {
        suggestions: { title: "Too Much Love", album_artist: "Artist", artist: "Artist", year: "2001", genre: "soul" },
        tracks: [{ filename: "01 - One.flac", suggestions: { title: "One!" } }],
        notes: "Derived from MusicBrainz.",
        confidence: "high",
        mb_release_group_mbid: ANCHOR,
      },
    },
    ...over,
  });
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
}
const jpeg = () =>
  new Response(new Uint8Array([0xff, 0xd8, 0xff]), { headers: { "content-type": "image/jpeg" } });

/** What each cover-preview request answers, in turn (last one repeats). */
let previewAnswers: (() => Response)[];
let fetchMock: ReturnType<typeof vi.fn>;

beforeEach(() => {
  previewAnswers = [() => jpeg()];
  fetchMock = vi.fn(async (url: string, _init?: RequestInit) => {
    if (url.endsWith("/cover-preview")) {
      const next = previewAnswers.length > 1 ? previewAnswers.shift()! : previewAnswers[0];
      return next();
    }
    return json({ detail: "not found" }, 404);
  });
  vi.stubGlobal("fetch", fetchMock);
  resetAlbumChanges();
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

interface Setup {
  album?: Album;
  res?: AlbumResolution | null;
  jobs?: Job[];
}

function renderPanel({ album = ALBUM, res = resolution(), jobs = [] }: Setup = {}) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["config"], { library_dir: "/music", exists: true } as AppConfig);
  qc.setQueryData(["jobs"], jobs);
  qc.setQueryData(["research", "work"], []);
  qc.setQueryData(["checks"], []);
  qc.setQueryData(["tracks", album.id], { album_id: album.id, tracks: TRACKS });
  if (res) qc.setQueryData(["album-resolution", album.id], res);
  const utils = render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <AlbumPanel album={album} onClose={() => {}} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return { ...utils, qc };
}

const panel = () => screen.getByRole("complementary");
const diff = () => screen.queryByRole("region", { name: /corrections/i });
/** What the diff proposes, as text; nothing in it can be ticked. */
const proposed = () => {
  expect(within(diff()!).queryAllByRole("checkbox")).toHaveLength(0);
  return diff()!.textContent ?? "";
};
const footerButton = (name: string | RegExp) => within(panel()).queryByRole("button", { name });
const previewRequests = () => fetchMock.mock.calls.filter(([url]) => String(url).endsWith("/cover-preview"));

/** The hero's Cover menu, opened by keyboard. */
const openCoverMenu = async (name: string) => {
  const trigger = within(panel()).getByRole("button", { name });
  fireEvent.keyDown(trigger, { key: "Enter" });
  return screen.findByRole("menu");
};
/** Every request that was not a read. */
const writes = () =>
  fetchMock.mock.calls.filter(([, init]) => ((init as RequestInit | undefined)?.method ?? "GET") !== "GET");

describe("one diff, two feeds", () => {
  it("resolver data: rows that write nothing; Preview changes opens the stored match's", async () => {
    renderPanel();
    expect(diff()).toHaveAccessibleName("MusicBrainz corrections");
    expect(proposed()).toContain("Too Much Love");
    expect(proposed()).toContain("genre");
    expect(footerButton(/^Apply/)).toBeNull();
    fireEvent.click(footerButton("Preview changes…")!);
    expect(getAlbumChanges()).toEqual({ albumId: "a1", source: { kind: "stored_match" } });
    expect(writes()).toHaveLength(0);
    expect(within(panel()).getByText("Tracks")).toBeInTheDocument();
    expect(within(panel()).getByText("Album info")).toBeInTheDocument();
  });

  it("a finished job's result shows the same values, and is decided in Review", () => {
    renderPanel({ jobs: [finishedJob()], res: resolution({ anchor: null }) });
    expect(diff()).toHaveAccessibleName("Suggested corrections");
    expect(proposed()).toContain("Too Much Love");
    expect(panel()).toHaveTextContent("Derived from MusicBrainz.");
    expect(within(panel()).getByRole("link", { name: "Decide in Review" })).toHaveAttribute(
      "href",
      expect.stringContaining("job=j1"),
    );
    expect(footerButton("Preview changes…")).toBeNull();
  });

  it("whitespace-only or unchanged proposals make no rows", () => {
    const job = finishedJob({
      result: {
        metadata: {
          suggestions: { title: "  So Much  In Love ", year: "   ", genre: "" },
          tracks: [{ filename: "01 - One.flac", suggestions: { title: " " } }],
          notes: "",
          confidence: "high",
        },
      },
    });
    renderPanel({ jobs: [job] });
    expect(diff()).toHaveTextContent("No corrections to apply.");
    expect(footerButton("Discard")).toBeInTheDocument();
  });

  it("an album the resolver has nothing to correct shows no diff", () => {
    renderPanel({
      res: resolution({ canonical_title: fact("So Much In Love"), canonical_genre: null, tracks: [] }),
    });
    expect(diff()).toBeNull();
    expect(footerButton("Preview changes…")).toBeNull();
    expect(footerButton("Discard")).toBeNull();
  });

  it("Discard hides either feed and writes nothing", () => {
    const { unmount } = renderPanel({ jobs: [finishedJob()], res: resolution({ anchor: null }) });
    fireEvent.click(footerButton("Discard")!);
    expect(diff()).toBeNull();
    unmount();

    renderPanel();
    fireEvent.click(footerButton("Discard")!);
    expect(diff()).toBeNull();
    expect(writes()).toHaveLength(0);
  });

  it("a job's cover previews through the job route", async () => {
    const job = finishedJob({
      job_type: "metadata+cover",
      result: {
        ...finishedJob().result!,
        cover: { cover_url: CAA, source: "Cover Art Archive", notes: "", confidence: "high" },
      },
    });
    renderPanel({ jobs: [job] });
    await within(diff()!).findByAltText("proposed cover");
    expect(fetchMock).toHaveBeenCalledWith("/api/ai/jobs/j1/cover-preview", expect.anything());
    expect(fetchMock).not.toHaveBeenCalledWith("/api/albums/a1/cover-preview", expect.anything());
  });
});

describe("the hero's Cover control", () => {
  it("'Use MusicBrainz cover' holds the image and opens the changes dialog", async () => {
    const art = { token: "t1", mime: "image/jpeg", width: 4, height: 4 };
    fetchMock.mockImplementation(async (url: string) =>
      url.endsWith("/editions/art") ? json(art) : json({ detail: "not found" }, 404),
    );
    renderPanel();
    const menu = await openCoverMenu("Change cover");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Use MusicBrainz cover" }));
    await waitFor(() =>
      expect(getAlbumChanges()).toEqual({ albumId: "a1", source: { kind: "supplied_cover", art } }),
    );
    expect(writes().map(([url]) => url)).toEqual(["/api/albums/a1/editions/art"]);
    expect(previewRequests()).toHaveLength(0);
  });

  it("an album without a cover: 'Add cover', upload opens 'Add cover'", async () => {
    renderPanel({ album: NO_COVER });
    const button = within(panel()).getByRole("button", { name: "Add cover" });
    const menu = await openCoverMenu("Add cover");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Upload, paste or URL…" }));
    const dialog = await screen.findByRole("dialog", { name: "Add cover" });
    await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(document.activeElement).toBe(button);
  });

  it("no MusicBrainz cover to offer: only upload", async () => {
    renderPanel({ res: resolution({ cover_url: null }) });
    const menu = await openCoverMenu("Change cover");
    expect(within(menu).getAllByRole("menuitem").map((i) => i.textContent?.trim())).toEqual([
      "Upload, paste or URL…",
      "Request cover research…",
    ]);
  });
});

describe("corrections after a lookup", () => {
  it("shows none for an album with nothing held, and shows them once it is looked up", async () => {
    fetchMock.mockImplementation(async (url: string) => {
      if (url.endsWith("/resolution/stored")) return json(null);
      if (url.endsWith("/resolution")) return json(resolution());
      return json({ detail: "not found" }, 404);
    });
    renderPanel({ res: null });
    await act(async () => {});
    expect(diff()).toBeNull();
    fireEvent.click(within(panel()).getByRole("button", { name: "Look up this album" }));
    await waitFor(() => expect(diff()).toHaveAccessibleName("MusicBrainz corrections"));
    expect(previewRequests()).toHaveLength(0);
  });
});

describe("Request research", () => {
  it("is offered with no model gating; corrections still work and nothing names AI", async () => {
    renderPanel();
    expect(footerButton("Request research…")).toBeEnabled();
    expect(panel()).not.toHaveTextContent(/\bAI\b|Claude/);
    expect(footerButton("Preview changes…")).toBeInTheDocument();
  });

  it("'Request research…' opens the hint dialog", async () => {
    renderPanel();
    fireEvent.click(footerButton("Request research…")!);
    const dialog = await screen.findByRole("dialog", { name: /Suggest metadata fixes/ });
    fireEvent.click(within(dialog).getByRole("button", { name: "Continue" }));
    expect(dialog).toHaveTextContent("No file is changed");
    expect(within(dialog).getByRole("button", { name: "Send to assistant" })).toBeEnabled();
  });

  it("the Cover menu offers cover research", async () => {
    renderPanel();
    fireEvent.keyDown(within(panel()).getByRole("button", { name: "Change cover" }), { key: "Enter" });
    const menu = await screen.findByRole("menu");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Request cover research…" }));
    const dialog = await screen.findByRole("dialog", { name: /Find cover art/ });
    fireEvent.click(within(dialog).getByRole("button", { name: "Continue" }));
    expect(dialog).toHaveTextContent("No file is changed");
    expect(within(dialog).getByRole("button", { name: "Send to assistant" })).toBeEnabled();
  });

  it("with a job under review, the button is disabled and says why", () => {
    renderPanel({ jobs: [finishedJob()] });
    expect(diff()).toHaveAccessibleName("Suggested corrections");
    expect(footerButton("Request research…")).toBeDisabled();
    expect(footerButton("Request research…")).toHaveAttribute("title", "Research is already requested for this album");
  });
});

describe("a Missing album", () => {
  it("shows no corrections from either feed and no Cover control", async () => {
    const missing = { ...NO_COVER, missing_since: "2026-11-01T10:00:00Z" };
    renderPanel({ album: missing, jobs: [finishedJob()] });
    await act(async () => {});
    expect(diff()).toBeNull();
    expect(within(panel()).queryByRole("button", { name: /cover/i })).toBeNull();
    expect(footerButton(/^Preview|Discard|Decide/)).toBeNull();
    expect(fetchMock).not.toHaveBeenCalledWith(expect.stringMatching(/cover-preview$/), expect.anything());
  });
});
