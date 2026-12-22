/**
 * Path entry: the Library empty state carries the path entry
 * itself; a saved, existing directory shows the grid and opens the scan
 * stream at once. In the desktop window (the `window.__musaicDesktop`
 * marker its initialization script defines) a native folder picker is
 * offered through POST /__musaic/dialog/folder and the browser-only help
 * text is not shown; in a plain browser the text field stays. Settings
 * keeps its field and goes to the grid after a save.
 */
import { afterEach, beforeEach, describe, it, expect, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import { toast } from "sonner";

import LibraryPage from "@/pages/Library";
import { resetScanSession } from "@/lib/scanSession";
import { resetScanActivity } from "@/lib/scanActivity";
import SettingsPage from "@/pages/Settings";
import { MockEventSource } from "@/test/setup";
import type { AppConfig } from "@/lib/types";

const BROWSER_HELP = /browser file dialog returns files, not folders/;
const PICKED = "/srv/music/FLAC";

interface Call {
  url: string;
  method: string;
  body: unknown;
}

let calls: Call[];
let configAfterSave: AppConfig;
/** When set, POST /api/config refuses with this reason (400). */
let configRefusal: string | null;

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
}

beforeEach(() => {
  calls = [];
  configRefusal = null;
  resetScanSession();
  resetScanActivity();
  MockEventSource.instances.length = 0;
  configAfterSave = { library_dir: PICKED, exists: true } as AppConfig;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      calls.push({ url: String(url), method, body: init?.body ? JSON.parse(String(init.body)) : undefined });
      if (url === "/__musaic/dialog/folder" && method === "POST") return json({ path: PICKED });
      if (url === "/api/config" && method === "POST") {
        return configRefusal ? json({ detail: configRefusal }, 400) : json(configAfterSave);
      }
      if (url === "/api/scan/start") return json({ status: "running", total: 0, scanned: 0, error: null });
      if (String(url).startsWith("/api/albums")) {
        return json({ albums: [], count: 0, library_dir: PICKED, scanned_at: null });
      }
      return json({ detail: "not found" }, 404);
    }),
  );
});
afterEach(() => {
  vi.unstubAllGlobals();
  delete (window as { __musaicDesktop?: unknown }).__musaicDesktop;
});

function client(config: AppConfig): QueryClient {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["config"], config);
  qc.setQueryData(["jobs"], []);
  qc.setQueryData(["albums-snapshot"], []);
  return qc;
}

function renderLibrary(config: AppConfig = { library_dir: null, exists: false } as AppConfig) {
  return render(
    <QueryClientProvider client={client(config)}>
      <MemoryRouter initialEntries={["/library"]}>
        <Routes>
          <Route path="/library" element={<LibraryPage />} />
          <Route path="/settings" element={<div>SETTINGS PAGE</div>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const scanStarts = () => calls.filter((c) => c.url === "/api/scan/start" && c.method === "POST");
const openedStreams = () => MockEventSource.instances.filter((e) => e.url.startsWith("/api/scan/stream"));

describe("library path entry", () => {
  it("browser: the empty state has the text field (no Settings link, no picker) and saving scans at once", async () => {
    renderLibrary();
    expect(screen.queryByText("Set library directory in Settings")).toBeNull();
    expect(screen.queryByRole("button", { name: /Choose .*folder/ })).toBeNull();
    expect(screen.getByText(BROWSER_HELP)).toBeInTheDocument();

    fireEvent.change(screen.getByRole("textbox", { name: "Library directory path" }), {
      target: { value: `  ${PICKED}  ` },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(scanStarts().length).toBe(1));
    expect(openedStreams()).toHaveLength(0);
    const post = calls.find((c) => c.url === "/api/config" && c.method === "POST");
    expect(post?.body).toEqual({ library_dir: PICKED });
    // The grid replaced the empty state.
    expect(screen.queryByText("Where's your music?")).toBeNull();
  });

  it("desktop window: a native folder picker saves the chosen folder; no browser help text", async () => {
    (window as { __musaicDesktop?: unknown }).__musaicDesktop = Object.freeze({ folderPicker: true });
    renderLibrary();
    expect(screen.queryByText(BROWSER_HELP)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Choose music folder…" }));

    await waitFor(() => expect(scanStarts().length).toBe(1));
    expect(openedStreams()).toHaveLength(0);
    const order = calls.filter((c) => c.method === "POST").map((c) => c.url);
    expect(order.slice(0, 2)).toEqual(["/__musaic/dialog/folder", "/api/config"]);
    expect(calls.find((c) => c.url === "/api/config")?.body).toEqual({ library_dir: PICKED });
  });

  it("desktop window: a cancelled picker saves nothing", async () => {
    (window as { __musaicDesktop?: unknown }).__musaicDesktop = Object.freeze({ folderPicker: true });
    vi.mocked(fetch).mockImplementation(async (url, init) => {
      calls.push({ url: String(url), method: init?.method ?? "GET", body: undefined });
      return url === "/__musaic/dialog/folder" ? json({ path: null }) : json({ detail: "not found" }, 404);
    });
    renderLibrary();
    fireEvent.click(screen.getByRole("button", { name: "Choose music folder…" }));
    await waitFor(() => expect(calls.some((c) => c.url === "/__musaic/dialog/folder")).toBe(true));
    await new Promise((r) => setTimeout(r, 20));
    expect(calls.some((c) => c.url === "/api/config")).toBe(false);
    expect(screen.getByText("Where's your music?")).toBeInTheDocument();
  });

  it("a cancelled chooser sends nothing, shows nothing and returns focus to its button", async () => {
    (window as { __musaicDesktop?: unknown }).__musaicDesktop = Object.freeze({ folderPicker: true });
    vi.mocked(fetch).mockImplementation(async (url, init) => {
      calls.push({ url: String(url), method: init?.method ?? "GET", body: undefined });
      return url === "/__musaic/dialog/folder" ? json({ path: null }) : json({ detail: "not found" }, 404);
    });
    renderLibrary();
    const choose = screen.getByRole("button", { name: "Choose music folder…" });
    choose.focus();
    fireEvent.click(choose);
    await waitFor(() => expect(choose).toHaveFocus());
    expect(calls.filter((c) => c.method === "POST").map((c) => c.url)).toEqual(["/__musaic/dialog/folder"]);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByRole("textbox", { name: "Library directory path" })).toBeNull();
  });

  it("a chooser that cannot open says why and focuses the path field", async () => {
    (window as { __musaicDesktop?: unknown }).__musaicDesktop = Object.freeze({ folderPicker: true });
    vi.mocked(fetch).mockImplementation(async (url) =>
      url === "/__musaic/dialog/folder" ? json({ detail: "no chooser" }, 500) : json({ detail: "not found" }, 404),
    );
    renderLibrary();
    fireEvent.click(screen.getByRole("button", { name: "Choose music folder…" }));
    await waitFor(() => expect(screen.getByRole("textbox", { name: "Library directory path" })).toHaveFocus());
    expect(toast.error).toHaveBeenCalledWith("Couldn't open the folder picker", expect.anything());
  });

  it("a save refused because a scan runs says a scan is running", async () => {
    configRefusal =
      "Cannot restore the database while a scan, check run, apply or other change to the library is in progress. Try again when it finishes.";
    renderLibrary();
    const field = screen.getByRole("textbox", { name: "Library directory path" });
    fireEvent.change(field, { target: { value: PICKED } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("A scan or other work on the library is running");
    expect(alert).not.toHaveTextContent("restore");
    await waitFor(() => expect(field).toHaveFocus());
  });

  it("after a save the list region has focus; choosing the folder in use starts at most one scan", async () => {
    renderLibrary();
    const field = screen.getByRole("textbox", { name: "Library directory path" });
    fireEvent.change(field, { target: { value: PICKED } });
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.keyDown(field, { key: "Enter" });
    await waitFor(() => expect(scanStarts()).toHaveLength(1));
    await waitFor(() => expect(document.activeElement).toHaveAttribute("data-library-list"));
    expect(scanStarts()).toHaveLength(1);
  });

  it("a refused path shows the reason beside the field, keeps what was typed, and a retry works", async () => {
    configRefusal = "Not a directory: /nope";
    renderLibrary();
    const field = screen.getByRole("textbox", { name: "Library directory path" });
    fireEvent.change(field, { target: { value: "/nope" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Not saved. There is no folder at /nope.");
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(field).toHaveValue("/nope");
    expect(scanStarts().length).toBe(0);
    expect(screen.getByText("Where's your music?")).toBeInTheDocument();
    await waitFor(() => expect(field).toHaveFocus());

    // Typing clears the message; a good path then saves and scans.
    configRefusal = null;
    fireEvent.change(field, { target: { value: PICKED } });
    expect(screen.queryByRole("alert")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(scanStarts().length).toBe(1));
    expect(openedStreams()).toHaveLength(0);
  });

  it("an unreadable folder is explained in plain words", async () => {
    configRefusal = "Cannot read folder: /locked (Permission denied (os error 13))";
    renderLibrary();
    fireEvent.change(screen.getByRole("textbox", { name: "Library directory path" }), {
      target: { value: "/locked" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Not saved. Musaic can't open /locked. Check that it is connected and that you may read it.",
    );
  });

  it("Settings: the field still works and a save goes to the grid", async () => {
    render(
      <QueryClientProvider client={client({ library_dir: null, exists: false } as AppConfig)}>
        <MemoryRouter initialEntries={["/settings"]}>
          <Routes>
            <Route path="/settings" element={<SettingsPage />} />
            <Route path="/library" element={<div>LIBRARY GRID</div>} />
          </Routes>
        </MemoryRouter>
      </QueryClientProvider>,
    );
    expect(screen.getByText(BROWSER_HELP)).toBeInTheDocument();
    const field = screen.getByRole("textbox", { name: "Library directory path" });
    fireEvent.change(field, { target: { value: PICKED } });
    fireEvent.click(within(field.parentElement!).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(screen.getByText("LIBRARY GRID")).toBeInTheDocument());
    expect(calls.find((c) => c.url === "/api/config" && c.method === "POST")?.body).toEqual({ library_dir: PICKED });
  });

  it("Settings in the desktop window: picker offered, browser help text gone", () => {
    (window as { __musaicDesktop?: unknown }).__musaicDesktop = Object.freeze({ folderPicker: true });
    render(
      <QueryClientProvider client={client({ library_dir: null, exists: false } as AppConfig)}>
        <MemoryRouter initialEntries={["/settings"]}>
          <SettingsPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    expect(screen.getByRole("button", { name: "Choose folder…" })).toBeInTheDocument();
    expect(screen.queryByText(BROWSER_HELP)).toBeNull();
  });
});
