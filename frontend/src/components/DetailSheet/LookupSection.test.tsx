/**
 * The explicit lookup in the album panel: what it says before it is used,
 * while it runs, and for each outcome.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

import AlbumPanel from "./index";
import { ACTION_EFFECTS } from "@/lib/actionEffects";
import { resetApplyRegistryForTests } from "@/lib/applyRegistry";
import { makeAlbum } from "@/test/fixtures";
import type { Album, AppConfig } from "@/lib/types";

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const fact = (value: string) => ({ value, source: "musicbrainz", confidence: 1 });
const answer = (id: string, mbid: string | null, extra: object = {}) => ({
  album_id: id,
  anchor: mbid ? fact(mbid) : null,
  anchor_strategy: mbid ? "dir-search" : null,
  canonical_title: mbid ? fact("Canonical Title") : null,
  canonical_album_artist: null,
  canonical_year: null,
  canonical_album_artist_sort: null,
  canonical_genre: null,
  cover_url: null,
  tracks: [],
  unresolved_track_count: 0,
  notes: [],
  ...extra,
});

const A = makeAlbum({ id: "a1", title: "Album A" });
const B = makeAlbum({ id: "a2", title: "Album B" });

let calls: { method: string; url: string }[];
let release: ((r: Response) => void) | null;
let keySet: boolean;

beforeEach(() => {
  resetApplyRegistryForTests();
  calls = [];
  release = null;
  keySet = false;
  vi.stubGlobal(
    "fetch",
    vi.fn((url: string, init?: RequestInit) => {
      const path = String(url);
      calls.push({ method: init?.method ?? "GET", url: path });
      if (path.endsWith("/resolution/stored")) return Promise.resolve(json(null));
      if (/\/resolution(\?|$)/.test(path)) {
        return new Promise<Response>((resolve) => {
          release = resolve;
        });
      }
      if (path === "/api/settings") return Promise.resolve(json({ acoustid_api_key_set: keySet }));
      if (path.endsWith("/tracks")) return Promise.resolve(json({ tracks: [] }));
      return Promise.resolve(json({ detail: "not found" }, 404));
    }),
  );
});
afterEach(() => vi.unstubAllGlobals());

function setup(album: Album = A) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["config"], { library_dir: "/music", exists: true } as AppConfig);
  qc.setQueryData(["jobs"], []);
  const view = (a: Album) => (
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <AlbumPanel album={a} onClose={() => {}} onCompare={() => {}} />
      </MemoryRouter>
    </QueryClientProvider>
  );
  const utils = render(view(album));
  return { ...utils, show: (a: Album) => utils.rerender(view(a)) };
}

const lookups = () => calls.filter((c) => /\/resolution(\?|$)/.test(c.url)).map((c) => c.url);
const button = () => screen.getByRole("button", { name: "Look up this album" });
const outcome = () => screen.getByRole("status", { name: "Lookup result" });
const respond = async (r: Response) => {
  await waitFor(() => expect(release).not.toBeNull());
  await act(async () => release!(r));
  release = null;
};

describe("Look up this album", () => {
  it("says what it does before it is used, and is busy while it runs", async () => {
    setup();
    expect(button()).toHaveAccessibleDescription(ACTION_EFFECTS.lookup.statement);
    expect(screen.getByText(ACTION_EFFECTS.lookup.statement)).toBeVisible();
    expect(lookups()).toEqual([]);
    expect(outcome()).toBeEmptyDOMElement();

    fireEvent.click(button());
    await waitFor(() => expect(button()).toHaveAttribute("aria-busy", "true"));
    fireEvent.click(button());
    expect(lookups()).toEqual(["/api/albums/a1/resolution"]);
    // The panel stays usable.
    expect(screen.getByRole("button", { name: "Close album panel" })).toBeEnabled();
    await respond(json(answer("a1", "mb-1")));
    await waitFor(() => expect(outcome()).toHaveTextContent("Match found."));
    expect(screen.getAllByRole("status", { name: "Lookup result" })).toHaveLength(1);
    expect(screen.getByRole("region", { name: /corrections/i })).toBeInTheDocument();
    // Nothing is written until Apply.
    expect(calls.filter((c) => c.method !== "GET")).toEqual([]);
  });

  it("says no match by name, and offers matching by audio only then", async () => {
    setup();
    expect(screen.queryByRole("button", { name: "Match by audio" })).toBeNull();
    fireEvent.click(button());
    await respond(json(answer("a1", null)));
    await waitFor(() => expect(outcome()).toHaveTextContent("No match found by name."));
    fireEvent.click(screen.getByRole("button", { name: "Match by audio" }));
    expect(screen.getByRole("link", { name: "Add a key in Settings" })).toHaveAttribute(
      "href",
      "/settings#acoustid-key",
    );
    expect(screen.getByText(/free for non-commercial use/)).toBeInTheDocument();
    expect(lookups()).toHaveLength(1);
  });

  it("matches by audio with one request when there is a key", async () => {
    keySet = true;
    setup();
    fireEvent.click(button());
    await respond(json(answer("a1", null)));
    await waitFor(() => expect(calls.some((c) => c.url === "/api/settings")).toBe(true));
    await act(async () => {});
    fireEvent.click(screen.getByRole("button", { name: "Match by audio" }));
    await respond(json(answer("a1", null)));
    expect(lookups()).toEqual([
      "/api/albums/a1/resolution",
      "/api/albums/a1/resolution?force=true",
    ]);
    await waitFor(() =>
      expect(outcome()).toHaveTextContent("No match found by name or by audio."),
    );
  });

  it("does not say no match by audio when matching by audio did not finish", async () => {
    keySet = true;
    setup();
    fireEvent.click(button());
    await respond(json(answer("a1", null, { audio_incomplete: true })));
    // Only the name was asked about here.
    await waitFor(() => expect(outcome()).toHaveTextContent("No match found by name."));
    await act(async () => {});
    fireEvent.click(screen.getByRole("button", { name: "Match by audio" }));
    await respond(json(answer("a1", null, { audio_incomplete: true })));
    await waitFor(() => expect(outcome()).toHaveTextContent(/Matching by audio did not finish/));
    expect(outcome()).not.toHaveTextContent("by audio.");
    // It can be asked for again.
    fireEvent.click(screen.getByRole("button", { name: "Match by audio" }));
    await waitFor(() => expect(lookups()).toHaveLength(3));
  });

  it("never calls an unreachable catalog no match, and offers Try again", async () => {
    setup();
    fireEvent.click(button());
    await respond(json(answer("a1", null, { incomplete: true })));
    await waitFor(() => expect(outcome()).toHaveTextContent("MusicBrainz could not be reached."));
    expect(screen.queryByText(/No match/)).toBeNull();
    expect(screen.queryByRole("button", { name: "Match by audio" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(lookups()).toHaveLength(2));
  });

  it("an incomplete answer with something to propose is found, and says so", async () => {
    setup();
    fireEvent.click(button());
    await respond(json(answer("a1", "mb-1", { incomplete: true })));
    await waitFor(() => expect(outcome()).toHaveTextContent(/Match found\..*could not be reached/));
  });

  it("shows the server's reason for a refusal", async () => {
    setup();
    fireEvent.click(button());
    await respond(json({ detail: "A database restore is running" }, 409));
    await waitFor(() =>
      expect(outcome()).toHaveTextContent("The lookup was refused: A database restore is running"),
    );
  });

  it("never shows one album's answer on another, and keeps it for the first", async () => {
    const panel = setup();
    fireEvent.click(button());
    panel.show(B);
    await respond(json(answer("a1", "mb-1")));
    expect(outcome()).toBeEmptyDOMElement();
    expect(screen.queryByRole("region", { name: /corrections/i })).toBeNull();
    panel.show(A);
    await waitFor(() => expect(outcome()).toHaveTextContent("Match found."));
    expect(lookups()).toHaveLength(1);
  });

  it("is not offered for a Missing album", () => {
    setup(makeAlbum({ id: "a1", missing_since: "2026-01-01T00:00:00Z" }));
    expect(within(screen.getByRole("complementary")).queryByRole("button", { name: "Look up this album" })).toBeNull();
  });
});

describe("Compare editions in the lookup section", () => {
  const entry = () => screen.queryByRole("button", { name: "Compare editions" });
  const heldCalls = () => calls.filter((c) => c.url.includes("/editions"));

  it("is offered for an album that is there, and opening the panel asks nothing", () => {
    setup();
    expect(entry()).toBeInTheDocument();
    expect(heldCalls()).toEqual([]);
  });

  it("is absent for a Missing album with nothing held", async () => {
    setup(makeAlbum({ id: "a1", title: "Album A", missing_since: "2026-01-02T00:00:00Z" }));
    await waitFor(() => expect(heldCalls()).toHaveLength(1));
    await act(async () => {});
    expect(entry()).toBeNull();
    expect(screen.queryByRole("button", { name: "Look up this album" })).toBeNull();
  });
});
