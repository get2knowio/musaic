/** The comparison of editions opened from the album panel belongs to the page:
 *  the panel goes when its album is renamed or removed, the comparison stays. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";

import LibraryPage from "@/pages/Library";
import { useLibraryEventsStream } from "@/hooks/useLibraryEventsStream";
import { held, HELD, serve } from "@/test/editions";
import { makeAlbum } from "@/test/fixtures";
import { MockEventSource } from "@/test/setup";
import type { AppConfig } from "@/lib/types";

afterEach(() => {
  vi.unstubAllGlobals();
  sessionStorage.clear();
});

const ALBUM = makeAlbum({ id: "a1", title: "Night Drive" });
const OTHER = makeAlbum({ id: "a2", title: "Tides" });

function Page() {
  useLibraryEventsStream();
  return (
    <main tabIndex={-1}>
      <Routes>
        <Route path="/library" element={<LibraryPage />}>
          <Route path=":albumId" element={null} />
        </Route>
      </Routes>
    </main>
  );
}

function setup() {
  const list = (albums: unknown[]) => ({ albums, count: albums.length, library_dir: "/music", scanned_at: null });
  const world = serve({ [HELD]: held(), "GET /api/albums": list([ALBUM, OTHER]) });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["config"], { library_dir: "/music", exists: true } as AppConfig);
  qc.setQueryData(["albums-snapshot"], [ALBUM, OTHER]);
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/library/a1"]}>
        <Page />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return { world, list };
}

const panel = () => document.getElementById("album-panel");

describe("Compare editions from the album panel", () => {
  it.each([
    ["renamed", "AlbumRenamed", { old_album_id: "a1", new_album_id: "b1" }, [makeAlbum({ id: "b1", title: "Night Drive" }), OTHER]],
    ["removed", "AlbumDeleted", { album_id: "a1" }, [OTHER]],
  ])("stays open, out of date, when its album is %s", async (_what, name, data, albums) => {
    const { world, list } = setup();
    const opener = await screen.findByRole("button", { name: "Compare editions" });
    opener.focus();
    fireEvent.click(opener);
    await screen.findByRole("table", { name: "Editions beside your files" });
    world.answers["GET /api/albums"] = list(albums);
    act(() => MockEventSource.last!.emit(name, data));
    await waitFor(() => expect(panel()).toBeNull());
    expect(screen.getByRole("table", { name: "Editions beside your files" })).toBeInTheDocument();
    expect(screen.getByText(/The album has changed since this was worked out/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(document.activeElement).not.toBe(document.body));
  });

  it("returns focus to what opened it", async () => {
    setup();
    const opener = await screen.findByRole("button", { name: "Compare editions" });
    opener.focus();
    fireEvent.click(opener);
    await screen.findByRole("table", { name: "Editions beside your files" });
    fireEvent.click(screen.getByRole("button", { name: "Skip" }));
    await waitFor(() => expect(document.activeElement).toBe(opener));
    expect(panel()).not.toBeNull();
  });
});
