/**
 * The two Resolve dialogs say what happens to the user's files (#196):
 * the outcome, not the mechanism; the destructive row action is labelled
 * by its effect. The requests they send are unchanged.
 */
import { useState } from "react";
import { afterEach, beforeEach, describe, it, expect, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import { toast } from "sonner";
import DuplicateResolveDialog from "@/components/DuplicateResolveDialog";
import ArtistSortResolveDialog from "@/components/ArtistSortResolveDialog";
import { getAlbumChanges, resetAlbumChanges } from "@/lib/albumChanges";
import FilenameMismatchResolveDialog from "@/components/FilenameMismatchResolveDialog";
import { makeAlbum } from "@/test/fixtures";
import type { Finding } from "@/lib/types";

const ALBUM_ID = "7ddd61e60067be1a";

interface Call {
  url: string;
  method: string;
  body: unknown;
}
let calls: Call[];
let routes: Record<string, unknown>;
/** Status for a route that does not answer 200. */
let statuses: Record<string, number>;

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
}

beforeEach(() => {
  calls = [];
  routes = {};
  statuses = {};
  vi.mocked(toast.success).mockClear();
  vi.mocked(toast.error).mockClear();
  vi.mocked(toast.warning).mockClear();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = typeof init?.body === "string" ? JSON.parse(init.body) : init?.body;
      calls.push({ url: String(url), method, body });
      const key = `${method} ${String(url)}`;
      const hit = routes[key];
      return hit === undefined ? json({ detail: "not found" }, 404) : json(hit, statuses[key] ?? 200);
    }),
  );
});
afterEach(() => {
  vi.unstubAllGlobals();
});

function wrap(ui: React.ReactElement) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  return render(<QueryClientProvider client={qc}>{ui}</QueryClientProvider>);
}

function makeFinding(id: number, check_id: string, detail: Record<string, unknown>): Finding {
  return {
    id,
    check_id,
    album_id: ALBUM_ID,
    severity: "warn",
    summary: "",
    detail,
    first_seen_at: "2026-11-14T00:00:00Z",
    last_seen_at: "2026-11-14T00:00:00Z",
    resolved_at: null,
    ignored_at: null,
    ignored_reason: null,
  };
}

const posts = () => calls.filter((c) => c.method === "POST");

describe("filename Resolve dialog copy", () => {
  const finding = makeFinding(11, "filename-mismatch", {});
  const plan = {
    album_id: ALBUM_ID,
    is_empty: false,
    dir_name: "Artist - Album [FLAC]",
    is_compilation: false,
    template: "{tracknumber:02} - {title}",
    dir_template: "{albumartist} - {album} [FLAC]",
    headline: "",
    dir_rename: { old: "artist - album", new: "Artist - Album [FLAC]" },
    renames: [
      { filename: "1.flac", expected: "01 - One.flac", tracknumber: "1", title: "One", artist: "", collides_with: null },
      { filename: "2.flac", expected: "02 - Two.flac", tracknumber: "2", title: "Two", artist: "", collides_with: null },
      { filename: "3.flac", expected: "02 - Two.flac", tracknumber: "2", title: "Two", artist: "", collides_with: "2.flac" },
    ],
  };

  beforeEach(() => {
    routes[`GET /api/checks/filename-mismatch/findings/11/plan-preview`] = plan;
    routes[`POST /api/checks/filename-mismatch/findings/11/apply`] = {
      ok: true, renamed: 2, errors: [], message: "Renamed 2 files",
    };
  });

  it("describes the outcome and drops the mechanism prose", async () => {
    wrap(<FilenameMismatchResolveDialog finding={finding} open onClose={() => {}} />);
    expect(
      await screen.findByText(/album folder do not match your templates\. Preview the file renames first/),
    ).toBeInTheDocument();
    expect(screen.getByText("Rename files to match your templates")).toBeInTheDocument();
    expect(screen.getByText(/File names:/)).toBeInTheDocument();
    expect(screen.getByText(/Folder name:/)).toBeInTheDocument();
    expect(screen.getByText("Renaming the folder is separate from the file names.")).toBeInTheDocument();
    expect(screen.getByText("Some files would get the same name")).toBeInTheDocument();
    expect(screen.getByText(/Only the names change/)).toBeInTheDocument();
    for (const gone of [/two-pass/, /temp name/, /internal id/, /URL bar/, /Dir template/, /File template/]) {
      expect(screen.queryByText(gone)).toBeNull();
    }
  });

  it("renames only the folder here, and previews the file renames", async () => {
    const onClose = vi.fn();
    wrap(<FilenameMismatchResolveDialog finding={finding} open onClose={onClose} />);
    fireEvent.click(await screen.findByRole("button", { name: "Rename folder" }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(posts()).toEqual([
      {
        url: "/api/checks/filename-mismatch/findings/11/apply",
        method: "POST",
        body: { plan: [], dir_rename: { old: "artist - album", new: "Artist - Album [FLAC]" } },
      },
    ]);
  });

  it("opens the changes dialog for the file names and writes nothing", async () => {
    resetAlbumChanges();
    const onClose = vi.fn();
    wrap(<FilenameMismatchResolveDialog finding={finding} open onClose={onClose} />);
    const preview = await screen.findByRole("button", { name: "Preview file renames…" });
    await waitFor(() => expect(preview).toBeEnabled());
    fireEvent.click(preview);
    expect(onClose).toHaveBeenCalled();
    await waitFor(() =>
      expect(getAlbumChanges()).toEqual({ albumId: ALBUM_ID, source: { kind: "file_names" } }),
    );
    expect(posts()).toEqual([]);
  });

  it("says plainly when there is nothing to rename", async () => {
    routes[`GET /api/checks/filename-mismatch/findings/11/plan-preview`] = {
      ...plan, is_empty: true, dir_rename: null, renames: [],
    };
    wrap(<FilenameMismatchResolveDialog finding={finding} open onClose={() => {}} />);
    expect(await screen.findByText("Already named correctly")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Preview file renames…" })).toBeDisabled();
    expect(screen.queryByRole("button", { name: "Rename folder" })).toBeNull();
  });

  const applyUrl = "POST /api/checks/filename-mismatch/findings/11/apply";
  const clickRename = async () =>
    fireEvent.click(await screen.findByRole("button", { name: "Rename folder" }));

  it("keeps the dialog open and names the files that were not found", async () => {
    routes[applyUrl] = {
      ok: true,
      renamed: 1,
      errors: [],
      message: "Renamed 1 files; 1 not found, skipped: '2.flac'",
      reason_code: "not_found",
      user_message: "Renamed 1 file. \u201c2.flac\u201d wasn't in the folder, so it was left alone.",
      skipped: [{ old: "2.flac", new: "02 - Two.flac", reason: "source_missing" }],
    };
    const onClose = vi.fn();
    wrap(<FilenameMismatchResolveDialog finding={finding} open onClose={onClose} />);
    await clickRename();
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Renamed 1 file");
    expect(alert).toHaveTextContent("2.flac");
    expect(alert).toHaveTextContent("wasn't in the folder");
    expect(alert).not.toHaveTextContent("not found, skipped");
    expect(toast.success).toHaveBeenCalledWith(
      "Renamed 1 file. \u201c2.flac\u201d wasn't in the folder, so it was left alone.",
    );
    expect(onClose).not.toHaveBeenCalled();
  });

  const RAW = "Refusing to overwrite an existing unrelated file: 01 - One.flac";
  const SENTENCE =
    "A file named \u201c01 - One.flac\u201d is already in the folder, so nothing was renamed. " +
    "Rename or move that file, then try again.";

  it("keeps the dialog open and shows the sentence, not the technical text, when the rename is refused", async () => {
    // The server answers a refusal with 409 and the sentence beside `detail`.
    routes[applyUrl] = { detail: RAW, reason_code: "already_exists", user_message: SENTENCE };
    statuses[applyUrl] = 409;
    const onClose = vi.fn();
    wrap(<FilenameMismatchResolveDialog finding={finding} open onClose={onClose} />);
    await clickRename();
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Couldn't rename the files");
    expect(alert).toHaveTextContent(SENTENCE);
    expect(alert).toHaveTextContent("No file was changed");
    expect(alert).not.toHaveTextContent("Refusing");
    expect(onClose).not.toHaveBeenCalled();
    // Not a red toast with the raw text either.
    expect(toast.error).not.toHaveBeenCalled();
    expect(vi.mocked(toast.warning).mock.calls.flat().join(" ")).not.toContain("Refusing");
  });

  it("never shows the technical message when the server sent no sentence", async () => {
    routes[applyUrl] = { ok: false, renamed: 0, errors: [], message: RAW };
    wrap(<FilenameMismatchResolveDialog finding={finding} open onClose={() => {}} />);
    await clickRename();
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Something went wrong while renaming");
    expect(alert).not.toHaveTextContent("Refusing");
    expect(alert).not.toHaveTextContent("01 - One.flac");
  });

  it("says the folder was renamed when only the files failed, in plain words", async () => {
    const sentence =
      "\u201c1.flac\u201d couldn't be renamed because Musaic isn't allowed to change it. " +
      "Check that you can change files in this folder, then try again.";
    routes[applyUrl] = {
      ok: false,
      renamed: 0,
      errors: ["Rename staging failed for '1.flac': Permission denied (os error 13)"],
      dir_renamed: true,
      new_album_id: "aaaaaaaaaaaaaaaa",
      message: "Rename staging failed for '1.flac': Permission denied (os error 13); no file was renamed",
      reason_code: "permission_denied",
      user_message: sentence,
    };
    wrap(<FilenameMismatchResolveDialog finding={finding} open onClose={() => {}} />);
    await clickRename();
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("The album folder was renamed");
    expect(alert).toHaveTextContent(sentence);
    expect(alert).not.toHaveTextContent("os error");
    expect(alert).not.toHaveTextContent("Permission denied");
    expect(alert).not.toHaveTextContent("Rename staging failed");
  });

  it("shows the sentence for a partly done rename, and in the toast", async () => {
    const sentence =
      "\u201c2.flac\u201d couldn't be renamed because another program is using it. " +
      "Close any program that has it open (a music player or a sync tool, for example), then try again.";
    routes[applyUrl] = {
      ok: false,
      renamed: 1,
      errors: ["2.flac \u2192 02 - Two.flac: The process cannot access the file (os error 32)"],
      message: "1 file; 1 error(s): not renamed '2.flac'",
      reason_code: "in_use",
      user_message: sentence,
    };
    wrap(<FilenameMismatchResolveDialog finding={finding} open onClose={() => {}} />);
    await clickRename();
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(sentence);
    expect(alert).toHaveTextContent("1 file had already been renamed");
    expect(alert).not.toHaveTextContent("error(s)");
    expect(alert).not.toHaveTextContent("os error");
    expect(toast.warning).toHaveBeenCalledWith(sentence);
  });
});

describe("duplicate Resolve dialog copy", () => {
  const finding = makeFinding(7, "duplicate-tracks", {
    filenames: ["01 - A.flac", "01 - A (1).flac"],
    durations_s: [200, 200],
  });

  beforeEach(() => {
    routes[`GET /api/checks/duplicate-tracks/findings/7/cluster-preview`] = {
      album_id: ALBUM_ID,
      is_empty: false,
      recording_mbid: null,
      filenames: ["01 - A.flac", "01 - A (1).flac"],
      durations_s: [200, 200],
      duplicate_count: 2,
      recommended_keep: null,
      recommended_reason: null,
      removed_filenames: [],
    };
    routes[`POST /api/checks/duplicate-tracks/findings/7/delete-file`] = {
      ok: true, message: "moved",
    };
  });

  it("labels the row action by its effect and drops the mechanism prose", async () => {
    wrap(<DuplicateResolveDialog finding={finding} open onClose={() => {}} />);
    expect(await screen.findByText("Remove duplicate copies")).toBeInTheDocument();
    expect(screen.getByText(/contain the same recording/)).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "Move to trash" })).toHaveLength(2);
    expect(screen.queryByRole("button", { name: "Delete" })).toBeNull();
    for (const gone of [/canonical/, /unlinked/, /~\/\.musaic/]) {
      expect(screen.queryByText(gone)).toBeNull();
    }
  });

  it("confirms, then sends the same delete-file request", async () => {
    wrap(<DuplicateResolveDialog finding={finding} open onClose={() => {}} />);
    const rows = await screen.findAllByRole("button", { name: "Move to trash" });
    fireEvent.click(rows[1]);
    const confirm = await screen.findByRole("dialog", { name: "Move this file to trash?" });
    expect(within(confirm).getByText(/will be moved to Musaic's trash folder/)).toBeInTheDocument();
    fireEvent.click(within(confirm).getByRole("button", { name: "Move to trash" }));
    await waitFor(() => expect(posts()).toHaveLength(1));
    expect(posts()[0]).toEqual({
      url: "/api/checks/duplicate-tracks/findings/7/delete-file",
      method: "POST",
      body: { filename: "01 - A (1).flac" },
    });
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith("Moved 01 - A (1).flac to trash", {
        description: "You can move it back from Musaic's trash folder.",
      }),
    );
  });

  describe("MusicBrainz lookup line", () => {
    const mbid = "c0000000-0000-4000-8000-00000000000c";
    const canonicalUrl = "GET /api/checks/duplicate-tracks/findings/7/canonical";
    const failure = (reason_code: string, reason: string) => ({
      title: null, artist: null, mbid, reason, reason_code,
    });

    it.each([
      ["not_found", "MusicBrainz didn't return a recording for that MBID"],
      [
        "unreachable",
        "Couldn't reach MusicBrainz. Check the internet connection and that offline mode is off, then reopen this dialog.",
      ],
      ["rate_limited", "MusicBrainz is busy or limiting requests. Wait a minute, then reopen this dialog."],
      ["service_error", "MusicBrainz reported an error (HTTP 500). Try again later."],
      ["unreadable_answer", "MusicBrainz sent an answer Musaic could not read. Try again later."],
    ])("shows the sentence for %s", async (code, sentence) => {
      routes[canonicalUrl] = failure(code, sentence);
      wrap(<DuplicateResolveDialog finding={finding} open onClose={() => {}} />);
      const line = await screen.findByText(sentence);
      expect(line.closest("[role=status]")).toHaveAttribute("data-reason-code", code);
    });

    it("says nothing for a cluster with no recording id", async () => {
      routes[canonicalUrl] = {
        title: null, artist: null, mbid: null,
        reason: "no recording MBID for this cluster", reason_code: "no_mbid",
      };
      wrap(<DuplicateResolveDialog finding={finding} open onClose={() => {}} />);
      await screen.findByText("Remove duplicate copies");
      await waitFor(() => expect(calls.some((c) => c.url.endsWith("/canonical"))).toBe(true));
      expect(screen.queryByText(/no recording MBID/)).toBeNull();
      expect(screen.queryByRole("status")).toBeNull();
    });

    it("shows the recording when MusicBrainz answered", async () => {
      routes[canonicalUrl] = {
        title: "Bridge", artist: "Someone", mbid, reason: null, reason_code: null,
      };
      wrap(<DuplicateResolveDialog finding={finding} open onClose={() => {}} />);
      expect(await screen.findByText(/MusicBrainz says this audio is/)).toBeInTheDocument();
    });
  });
});

describe("artist sort: nothing is written before the review is confirmed", () => {
  const cluster = (ids: string[], sort = "") => ({
    state: "unsorted",
    members: [
      { kind: "album", album_id: ids[0], dir_name: "Ray Conniff - One", album_artist: "Ray Conniff", sort },
      { kind: "album", album_id: ids[1], dir_name: "Ray Conniff - Two", album_artist: "Ray Conniff", sort },
      { kind: "track", album_id: ids[2], dir_name: "Various", artist: "Ray Conniff", filenames: ["01 - X.flac"], sort },
      { kind: "track", album_id: ids[2], dir_name: "Various", artist: "Conniff", filenames: ["02 - Y.flac"], sort },
    ],
  });
  const first = makeFinding(5, "inconsistent-artist-sort", cluster(["a1", "a2", "a3"]));
  const second = makeFinding(6, "inconsistent-artist-sort", cluster(["b1", "b2", "b3"]));
  const apply = (id: number) => `POST /api/checks/inconsistent-artist-sort/findings/${id}/apply-sort`;

  beforeEach(() => {
    routes[apply(5)] = { ok: true, applied: 2, distinct_albums: 3, sort_value: "Conniff, Ray", message: "" };
  });

  function dialog(props: Partial<React.ComponentProps<typeof ArtistSortResolveDialog>> = {}) {
    const onClose = vi.fn();
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
    qc.setQueryData(["albums-snapshot"], [
      makeAlbum({ id: "a1", title: "One" }),
      makeAlbum({ id: "a2", title: "Two", missing_since: "2026-11-01T00:00:00Z" }),
      makeAlbum({ id: "a3", title: "Mixed" }),
    ]);
    function Harness() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <button type="button" onClick={() => setOpen(true)}>
            Opener
          </button>
          <ArtistSortResolveDialog
            finding={first}
            open={open}
            onClose={() => {
              onClose();
              setOpen(false);
            }}
            {...props}
          />
        </>
      );
    }
    render(
      <QueryClientProvider client={qc}>
        <Harness />
      </QueryClientProvider>,
    );
    const opener = screen.getByRole("button", { name: "Opener" });
    opener.focus();
    fireEvent.click(opener);
    return { opener, onClose };
  }

  const field = () => screen.getByRole("textbox") as HTMLInputElement;
  const reviewButton = () => screen.getByRole("button", { name: "Review change" });
  const confirmButton = () => screen.queryByRole("button", { name: /^Confirm and write/ });
  const description = () =>
    document.getElementById(screen.getByRole("dialog").getAttribute("aria-describedby") ?? "")?.textContent ?? "";

  it("Enter in the field sends nothing and moves to Review change", () => {
    dialog();
    fireEvent.change(field(), { target: { value: "Conniff, Ray" } });
    field().focus();
    fireEvent.keyDown(field(), { key: "Enter" });
    expect(posts()).toEqual([]);
    expect(document.activeElement).toBe(reviewButton());
    expect(confirmButton()).toBeNull();
  });

  it("ignores Enter while text is being composed", () => {
    dialog();
    field().focus();
    fireEvent.keyDown(field(), { key: "Enter", isComposing: true });
    fireEvent.keyDown(field(), { key: "Enter", keyCode: 229 });
    expect(document.activeElement).toBe(field());
  });

  it("names the sort name and every album written to, and which will not be", () => {
    dialog();
    fireEvent.change(field(), { target: { value: "Conniff, Ray" } });
    fireEvent.click(reviewButton());
    expect(description()).toContain("Conniff, Ray");
    const listed = [...document.querySelectorAll("[data-written-album]")].map((li) => li.textContent);
    expect(listed).toHaveLength(3);
    expect(listed[0]).toContain("One");
    expect(listed[1]).toMatch(/Two.*missing, not written/i);
    expect(listed[2]).toContain("Mixed");
    expect(description()).not.toContain("outside the album");
    // The number is of the albums written, not of those listed.
    expect(description()).toContain("as the sort name to 2 albums");
  });

  it("does not count an album that is no longer in the library", () => {
    dialog({ finding: makeFinding(5, "inconsistent-artist-sort", cluster(["a1", "removed", "a3"])) });
    fireEvent.change(field(), { target: { value: "Conniff, Ray" } });
    fireEvent.click(reviewButton());
    const listed = [...document.querySelectorAll("[data-written-album]")].map((li) => li.textContent);
    expect(listed[1]).toBe("Ray Conniff - Two (no longer in the library, not written)");
    expect(description()).toContain("as the sort name to 2 albums");
  });

  it("says how many are outside the album being viewed", () => {
    dialog({ viewAlbumId: "a1" });
    fireEvent.change(field(), { target: { value: "Conniff, Ray" } });
    fireEvent.click(reviewButton());
    // Two others are listed; one of them is missing and is not written.
    expect(description()).toContain("1 of those written is outside the album you are viewing");
  });

  it("Back keeps the value, and only Confirm posts, once", async () => {
    dialog();
    fireEvent.change(field(), { target: { value: "Conniff, Ray" } });
    fireEvent.click(reviewButton());
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(field().value).toBe("Conniff, Ray");
    fireEvent.click(reviewButton());
    expect(posts()).toEqual([]);
    fireEvent.click(confirmButton()!);
    await waitFor(() => expect(posts()).toHaveLength(1));
    expect(posts()[0]!.body).toEqual({ sort_value: "Conniff, Ray" });
  });

  it("starts the next finding at its field, with nothing armed", async () => {
    dialog({ findings: [first, second] });
    fireEvent.change(field(), { target: { value: "Conniff, Ray" } });
    fireEvent.click(reviewButton());
    fireEvent.click(confirmButton()!);
    await waitFor(() => expect(screen.getByRole("dialog").textContent).toContain("2 of 2"));
    expect(confirmButton()).toBeNull();
    fireEvent.keyDown(field(), { key: "Enter" });
    expect(posts()).toHaveLength(1);
  });

  it.each<[string, boolean, () => void]>([
    ["Cancel at the field", false, () => fireEvent.click(screen.getByRole("button", { name: "Cancel" }))],
    ["Escape at the review", true, () => fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" })],
    ["Cancel at the review", true, () => fireEvent.click(screen.getByRole("button", { name: "Cancel" }))],
  ])("%s sends nothing and returns focus", async (_name, review, leave) => {
    const { opener, onClose } = dialog();
    if (review) fireEvent.click(reviewButton());
    leave();
    expect(onClose).toHaveBeenCalled();
    expect(posts()).toEqual([]);
    await waitFor(() => expect(document.activeElement).toBe(opener));
  });
});

describe("artist sort Resolve dialog copy", () => {
  const finding = makeFinding(5, "inconsistent-artist-sort", {
    state: "conflicting",
    members: [
      { kind: "album", album_id: "a1", dir_name: "Ray Conniff - One", album_artist: "Ray Conniff", sort: "Conniff, Ray" },
      { kind: "album", album_id: "a2", dir_name: "Ray Conniff - Two", album_artist: "Ray Conniff Orchestra", sort: "Ray Conniff" },
      { kind: "track", album_id: "a3", dir_name: "Various", artist: "Ray Conniff", filenames: ["01 - X.flac"], sort: "" },
    ],
  });
  beforeEach(() => {
    routes[`POST /api/checks/inconsistent-artist-sort/findings/5/apply-sort`] = {
      ok: true,
      applied: 2,
      cluster_size: 3,
      distinct_albums: 3,
      sort_value: "Conniff, Ray",
      message: "Wrote sort='Conniff, Ray' to 2 of 3 album(s) in the cluster.",
    };
  });

  it("says what will be written in plain words, without field keys or cluster", async () => {
    wrap(<ArtistSortResolveDialog finding={finding} open onClose={() => {}} />);
    expect(await screen.findByText("Give this artist one sort name")).toBeInTheDocument();
    expect(screen.getByText(/credit this artist in slightly different ways/)).toBeInTheDocument();
    expect(screen.getByText("Sort name")).toBeInTheDocument();
    expect(screen.getByText("3 items to update")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Review change" })).toBeInTheDocument();
    for (const gone of [/ALBUMARTISTSORT/, /ARTISTSORT/, /album_artist/, /cluster/i, /canonical/i, /Normalize/]) {
      expect(screen.queryByText(gone)).toBeNull();
    }
  });

  it("sends the same request and reports the result in plain words", async () => {
    wrap(<ArtistSortResolveDialog finding={finding} open onClose={() => {}} />);
    const input = await screen.findByRole("textbox");
    fireEvent.change(input, { target: { value: "Conniff, Ray" } });
    fireEvent.click(screen.getByRole("button", { name: "Review change" }));
    expect(posts()).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "Confirm and write" }));
    await waitFor(() => expect(posts()).toHaveLength(1));
    expect(posts()[0]).toEqual({
      url: "/api/checks/inconsistent-artist-sort/findings/5/apply-sort",
      method: "POST",
      body: { sort_value: "Conniff, Ray" },
    });
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith('Set the sort name to "Conniff, Ray" on 2 of 3 albums.'),
    );
  });
});
