/**
 * The Library page over a collection, with a fake layout (`test/layout.ts`):
 * what the large-collection tests of the list share.
 */
/* eslint-disable react-refresh/only-export-components -- a test helper */
import { useEffect } from "react";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Link, MemoryRouter, Route, Routes, useLocation, useNavigate } from "react-router-dom";
import { expect, vi } from "vitest";

import LibraryPage from "@/pages/Library";
import { useGlobalShortcuts } from "@/hooks/useGlobalShortcuts";
import { useTrackLibraryUrl } from "@/hooks/useRememberedLibraryUrl";
import { resetScanActivity } from "@/lib/scanActivity";
import { snapshotOf } from "@/test/reviewSnapshot";
import type { Album, AppConfig } from "@/lib/types";

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
}

const router: { go: (to: string) => void } = { go: () => {} };

function Shell() {
  useTrackLibraryUrl();
  useGlobalShortcuts();
  const location = useLocation();
  const navigate = useNavigate();
  useEffect(() => {
    router.go = (to) => navigate(to);
  });
  return (
    <>
      <div data-testid="where">{location.pathname + location.search}</div>
      <main>
        <Routes>
          <Route path="/library" element={<LibraryPage />}>
            <Route path=":albumId" element={null} />
          </Route>
          <Route path="/review" element={<Link to="/library">to the library</Link>} />
        </Routes>
      </main>
    </>
  );
}

/** Every request and stream address made since `renderLibrary`. */
export const requests: { url: string; method: string }[] = [];

export function renderLibrary(url: string, albums: Album[], { seeded = true } = {}) {
  let held = albums;
  requests.length = 0;
  sessionStorage.clear();
  resetScanActivity();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init?: RequestInit) => {
      requests.push({ url: String(path), method: init?.method ?? "GET" });
      if (String(path) === "/api/albums") {
        return json({ albums: held, count: held.length, library_dir: "/music", scanned_at: null });
      }
      return json({ detail: "not found" }, 404);
    }),
  );
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["config"], { library_dir: "/music", exists: true } as AppConfig);
  qc.setQueryData(["jobs"], []);
  qc.setQueryData(["review"], snapshotOf({}));
  if (seeded) qc.setQueryData(["albums-snapshot"], albums);
  const view = render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[url]}>
        <Shell />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return {
    ...view,
    qc,
    navigate: (to: string) => act(() => router.go(to)),
    /** A newer snapshot of the collection, as after a library event. */
    snapshot: async (next: Album[]) => {
      held = next;
      await act(async () => {
        // Newer than the list's own load, whatever the clock's grain.
        qc.setQueryData(["albums-snapshot"], next, { updatedAt: Date.now() + 1000 });
        // The query tells its readers a tick later.
        await new Promise((r) => setTimeout(r, 20));
      });
    },
  };
}

export const region = () => screen.getByRole("region", { name: "Albums" });
export const links = () => [...document.querySelectorAll<HTMLAnchorElement>("main [data-album-id]")];
export const link = (id: string) => document.querySelector<HTMLElement>(`main [data-album-id="${id}"]`);
export const itemOf = (id: string) => link(id)!.closest('[role="listitem"]')!;
export const panel = () => screen.queryByRole("complementary");
export const where = () => screen.getByTestId("where").textContent;
export const loaded = () => waitFor(() => expect(links().length).toBeGreaterThan(0));

/** Tab (with modifiers) on the focused element; true when the list left it alone. */
export function press(key: string, modifiers: Partial<KeyboardEventInit> = {}): boolean {
  return fireEvent.keyDown(document.activeElement!, { key, ...modifiers });
}
