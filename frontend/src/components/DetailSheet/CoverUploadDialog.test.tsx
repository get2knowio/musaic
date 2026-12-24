/** The cover dialog holds an image and previews it; it writes nothing. */
import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";

import CoverUploadDialog from "./CoverUploadDialog";
import { getAlbumChanges, resetAlbumChanges } from "@/lib/albumChanges";
import { makeAlbum } from "@/test/fixtures";
import type { Album } from "@/lib/types";

const show = (album: Album) => render(<CoverUploadDialog album={album} open onClose={vi.fn()} />);

describe("Enter in the address field", () => {
  it("sends nothing", () => {
    const sent = vi.fn();
    vi.stubGlobal("fetch", sent);
    show(makeAlbum({}));
    const field = screen.getByRole("textbox");
    fireEvent.change(field, { target: { value: "https://example.org/a.jpg" } });
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.keyUp(field, { key: "Enter" });
    expect(field.closest("form")).toBeNull();
    expect(sent).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });
});

describe("what the dialog's one action does", () => {
  it("previews, and says that nothing is written before approval", () => {
    show(makeAlbum({ has_embedded_cover: false, cover_file: null }));
    const button = screen.getByRole("button", { name: /Preview cover/ });
    expect(document.getElementById(button.getAttribute("aria-describedby") ?? "")?.textContent).toBe(
      "You see what would change before anything is written.",
    );
  });
});

describe("Preview cover", () => {
  it("holds the image from a link and opens the changes dialog with it", async () => {
    resetAlbumChanges();
    const art = { token: "t1", mime: "image/jpeg", width: 4, height: 4 };
    const sent = vi.fn(async () => new Response(JSON.stringify(art), { headers: { "content-type": "application/json" } }));
    vi.stubGlobal("fetch", sent);
    show(makeAlbum({ id: "a1" }));
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "https://example.org/a.jpg" } });
    fireEvent.click(screen.getByRole("button", { name: /Preview cover/ }));
    await waitFor(() =>
      expect(getAlbumChanges()).toEqual({ albumId: "a1", source: { kind: "supplied_cover", art } }),
    );
    expect(sent.mock.calls.map((c) => (c as unknown as [string])[0])).toEqual(["/api/albums/a1/editions/art"]);
    vi.unstubAllGlobals();
  });
});
