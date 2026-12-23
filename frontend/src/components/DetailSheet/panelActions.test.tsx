/**
 * Every action of a present album says what it writes before it runs
 * (spec 009, contracts/action-effects.md); a Missing album offers none.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

import AlbumPanel from "./index";
import BackupPanel from "@/pages/SettingsBackup";
import { ACTION_EFFECTS } from "@/lib/actionEffects";
import { resetApplyRegistryForTests } from "@/lib/applyRegistry";
import { makeAlbum } from "@/test/fixtures";
import type { Album, AppConfig } from "@/lib/types";

const track = {
  filename: "01.flac",
  tracknumber: "1",
  title: "One",
  artist: "",
  duration: 60,
  bpm: null,
  replaygain_track_gain: null,
};

beforeEach(() => {
  resetApplyRegistryForTests();
  localStorage.clear();
  window.__musaicDesktop = { reveal: true, fileManager: "Finder" };
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response('{"detail":"not found"}', { status: 404 })),
  );
});
afterEach(() => {
  delete window.__musaicDesktop;
  vi.unstubAllGlobals();
});

function client(album: Album): QueryClient {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["config"], { library_dir: "/music", exists: true } as AppConfig);
  qc.setQueryData(["jobs"], []);
  qc.setQueryData(["tracks", album.id], { album_id: album.id, tracks: [track] });
  return qc;
}

function renderPanel(album: Album) {
  render(
    <QueryClientProvider client={client(album)}>
      <MemoryRouter>
        <AlbumPanel album={album} onClose={() => {}} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return screen.getByRole("complementary");
}

/** Open a collapsed section by its heading. */
const open = (panel: HTMLElement, title: string) => {
  const toggle = within(panel).getByRole("button", { name: new RegExp(`^${title}`) });
  if (toggle.getAttribute("aria-expanded") === "false") fireEvent.click(toggle);
};
/** A control in the tab order. */
const reachable = (el: HTMLElement) => expect(el.tabIndex).toBeGreaterThanOrEqual(0);

describe("a present album", () => {
  const album = makeAlbum({ id: "here", title: "Here" });

  it("says what My Tags writes", () => {
    const panel = renderPanel(album);
    open(panel, "My Tags");
    const group = within(panel).getByRole("group", { name: "My Tags" });
    expect(group).toHaveAccessibleDescription(ACTION_EFFECTS["my-tags"].statement);
    expect(within(panel).getByText(ACTION_EFFECTS["my-tags"].statement)).toBeVisible();
  });

  it("says what a cover change writes, in the menu that starts one", async () => {
    const panel = renderPanel(album);
    const button = within(panel).getByRole("button", { name: "Change cover" });
    reachable(button);
    fireEvent.keyDown(button, { key: "Enter" });
    const menu = await screen.findByRole("menu");
    expect(within(menu).getByRole("menuitem", { name: "Upload, paste or URL…" })).toHaveAccessibleDescription(
      ACTION_EFFECTS.artwork.statement,
    );
    expect(within(menu).getByText(ACTION_EFFECTS.artwork.statement)).toBeVisible();
  });

  it("says that showing the folder changes nothing", () => {
    const panel = renderPanel(album);
    open(panel, "Album info");
    const reveal = within(panel).getByRole("button", { name: /Finder/ });
    reachable(reveal);
    expect(reveal).toHaveAccessibleDescription(ACTION_EFFECTS.reveal.statement);
  });

  it("says what analysis writes", () => {
    const panel = renderPanel(album);
    open(panel, "Audio analysis");
    const runs = within(panel).getAllByRole("button", { name: /Detect BPM|Calculate ReplayGain/ });
    expect(runs.length).toBeGreaterThan(0);
    for (const run of runs) {
      reachable(run);
      expect(run).toHaveAccessibleDescription(ACTION_EFFECTS.analysis.statement);
    }
  });
});

describe("a Missing album", () => {
  it("offers none of them", () => {
    const panel = renderPanel(makeAlbum({ id: "gone", missing_since: "2026-01-01T00:00:00Z" }));
    open(panel, "Album info");
    expect(within(panel).queryByRole("button", { name: /cover|Finder|Analyze|Look up/i })).toBeNull();
    for (const action of ["my-tags", "artwork", "analysis", "reveal", "lookup"] as const) {
      expect(panel).not.toHaveTextContent(ACTION_EFFECTS[action].statement);
    }
  });
});

describe("Settings, Backup", () => {
  it("says that a backup leaves the music alone", () => {
    render(
      <QueryClientProvider client={client(makeAlbum({}))}>
        <MemoryRouter>
          <BackupPanel />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    expect(screen.getByRole("button", { name: /Back up catalog database/ })).toHaveAccessibleDescription(
      ACTION_EFFECTS.backup.statement,
    );
  });
});
