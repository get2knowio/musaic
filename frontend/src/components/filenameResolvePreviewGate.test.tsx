/**
 * Rename in the filename Resolve dialog is offered only for a plan that was
 * re-derived successfully, for the finding on screen (#322). A stored plan
 * on the finding never stands in for it.
 */
import { afterEach, beforeEach, describe, it, expect, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import { getAlbumChanges, resetAlbumChanges } from "@/lib/albumChanges";
import FilenameMismatchResolveDialog from "@/components/FilenameMismatchResolveDialog";
import type { Finding } from "@/lib/types";

const SLOW = 4000;

type Handler = () => Response | Promise<Response>;
let queues: Record<string, Handler[]>;
let calls: { key: string; body: unknown }[];

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

/** Queue one answer for a route; the last answer is reused once the queue is down to one. */
const answer = (key: string, ...hs: Handler[]) => {
  queues[key] = [...(queues[key] ?? []), ...hs];
};

beforeEach(() => {
  queues = {};
  calls = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const key = `${init?.method ?? "GET"} ${String(url)}`;
      const body = typeof init?.body === "string" ? JSON.parse(init.body) : undefined;
      calls.push({ key, body });
      const q = queues[key];
      if (!q || q.length === 0) return json({ detail: "not found" }, 404);
      return (q.length > 1 ? q.shift()! : q[0])();
    }),
  );
});
afterEach(() => {
  vi.unstubAllGlobals();
});

const previewKey = (id: number) => `GET /api/checks/filename-mismatch/findings/${id}/plan-preview`;
const applyKey = (id: number) => `POST /api/checks/filename-mismatch/findings/${id}/apply`;
const applies = () => calls.filter((c) => c.key.startsWith("POST"));

const entry = (filename: string, expected: string) => ({
  filename, expected, tracknumber: "1", title: "T", artist: "", collides_with: null,
});
const plan = (renames: ReturnType<typeof entry>[]) => ({
  album_id: "a",
  is_empty: false,
  dir_name: "Artist - Album [FLAC]",
  is_compilation: false,
  template: "{title}",
  dir_template: "",
  headline: "",
  dir_rename: null,
  renames,
});

function finding(id: number, renames: ReturnType<typeof entry>[] = []): Finding {
  return {
    id,
    check_id: "filename-mismatch",
    album_id: `album-${id}`,
    severity: "warn",
    summary: "",
    detail: { renames },
    first_seen_at: "2026-11-14T00:00:00Z",
    last_seen_at: "2026-11-14T00:00:00Z",
    resolved_at: null,
    ignored_at: null,
    ignored_reason: null,
  };
}

function wrap(ui: React.ReactElement) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  return render(<QueryClientProvider client={qc}>{ui}</QueryClientProvider>);
}

const previewButton = () => screen.getByRole("button", { name: /^Preview file renames|^Loading/ });
const folderButton = () => screen.queryByRole("button", { name: /^Rename folder|^Renaming/ });
const failure = () => json({ detail: "boom" }, 500);

describe("filename Resolve dialog preview gate", () => {
  beforeEach(() => resetAlbumChanges());
  const dir = { old: "old dir", new: "New dir" };

  it("a stored plan plus a failed preview offers nothing; a successful retry offers both", async () => {
    const stored = finding(11, [entry("old.flac", "STORED.flac")]);
    // The query retries once by itself, so the failure is queued twice.
    answer(previewKey(11), failure, failure, () =>
      json({ ...plan([entry("old.flac", "FRESH.flac")]), dir_rename: dir }),
    );
    wrap(<FilenameMismatchResolveDialog finding={stored} open onClose={() => {}} />);

    await screen.findByText("Couldn't verify the current filenames", undefined, { timeout: SLOW });
    expect(previewButton()).toBeDisabled();
    expect(folderButton()).toBeNull();
    expect(screen.queryByText("STORED.flac")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Retry preview" }));
    await waitFor(() => expect(previewButton()).toBeEnabled());
    expect(folderButton()).toBeEnabled();
    expect(applies()).toEqual([]);
  });

  it("offers nothing while a retry is in flight", async () => {
    let release: (r: Response) => void = () => {};
    const slow = new Promise<Response>((res) => { release = res; });
    answer(previewKey(11), failure, failure, () => slow);
    wrap(<FilenameMismatchResolveDialog finding={finding(11)} open onClose={() => {}} />);

    await screen.findByText("Couldn't verify the current filenames", undefined, { timeout: SLOW });
    fireEvent.click(screen.getByRole("button", { name: "Retry preview" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Retry preview" })).toBeNull());
    expect(previewButton()).toBeDisabled();

    release(json(plan([entry("a.flac", "b.flac")])));
    await waitFor(() => expect(previewButton()).toBeEnabled());
  });

  it("after a failed folder rename offers nothing until the plan is read again", async () => {
    answer(previewKey(11), () => json({ ...plan([]), dir_rename: dir }), failure, failure);
    answer(applyKey(11), () => json({ ok: false, renamed: 0, errors: ["x"], message: "m" }));
    wrap(<FilenameMismatchResolveDialog finding={finding(11)} open onClose={() => {}} />);

    fireEvent.click(await screen.findByRole("button", { name: "Rename folder" }));
    await screen.findByRole("alert");
    expect(folderButton()).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Refresh preview" }));
    await screen.findByText("Couldn't verify the current filenames", undefined, { timeout: SLOW });
    expect(folderButton()).toBeNull();
    expect(applies()).toHaveLength(1);
  });

  it("switching findings never offers the previous finding's plan", async () => {
    let release: (r: Response) => void = () => {};
    const slow = new Promise<Response>((res) => { release = res; });
    const one = finding(11, [entry("stored.flac", "STORED.flac")]);
    const two = finding(12);
    answer(previewKey(11), () => json(plan([entry("1.flac", "A.flac")])));
    answer(previewKey(12), () => slow);
    wrap(<FilenameMismatchResolveDialog finding={one} findings={[one, two]} open onClose={() => {}} />);

    await waitFor(() => expect(previewButton()).toBeEnabled());
    expect(screen.getByText("Then opens the next finding (2 of 2).")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Skip →" }));
    await screen.findByText(/2 of 2/);
    expect(previewButton()).toBeDisabled();
    expect(document.body.textContent).not.toContain("A.flac");

    release(json(plan([entry("9.flac", "Z.flac")])));
    await waitFor(() => expect(previewButton()).toBeEnabled());
    fireEvent.click(previewButton());
    await waitFor(() =>
      expect(getAlbumChanges()).toEqual({ albumId: "album-12", source: { kind: "file_names" } }),
    );
    expect(applies()).toEqual([]);
  });

  it("a plan the server could not derive is not renamable", async () => {
    answer(previewKey(11), () => json({ ...plan([entry("1.flac", "A.flac")]), error: "disk went away" }));
    wrap(<FilenameMismatchResolveDialog finding={finding(11)} open onClose={() => {}} />);
    await screen.findByText("Couldn't verify the current filenames");
    expect(screen.getByText(/disk went away/)).toBeInTheDocument();
    expect(previewButton()).toBeDisabled();
    expect(screen.getByRole("button", { name: "Retry preview" })).toBeInTheDocument();
  });
});
