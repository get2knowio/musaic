/** The cover dialog says, beside its apply action, what applying writes. */
import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";

import CoverUploadDialog from "./CoverUploadDialog";
import { makeAlbum } from "@/test/fixtures";
import type { Album } from "@/lib/types";

const show = (album: Album) => render(<CoverUploadDialog album={album} open onClose={vi.fn()} />);

function effect(): string {
  const button = screen.getByRole("button", { name: /Apply cover/ });
  return document.getElementById(button.getAttribute("aria-describedby") ?? "")?.textContent ?? "";
}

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

describe("what Apply cover writes", () => {
  it("is the button's description", () => {
    show(makeAlbum({ has_embedded_cover: false, cover_file: null }));
    expect(effect()).toContain("embedded in the album's files");
    expect(effect()).toContain("written as its cover file");
    expect(effect()).not.toContain("replacing");
  });

  it.each([
    ["an embedded cover", { has_embedded_cover: true, cover_file: null }],
    ["a cover file", { has_embedded_cover: false, cover_file: "cover.jpg" }],
  ])("says that it replaces %s", (_name, over) => {
    show(makeAlbum(over));
    expect(effect()).toContain("replacing the current cover");
  });
});
