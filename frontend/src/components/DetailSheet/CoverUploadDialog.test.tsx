/** The cover dialog says, beside its apply action, what applying writes. */
import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";

import CoverUploadDialog from "./CoverUploadDialog";
import { ACTION_EFFECTS } from "@/lib/actionEffects";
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
  it("is the button's description, from the table", () => {
    show(makeAlbum({ has_embedded_cover: false, cover_file: null }));
    expect(effect()).toBe(ACTION_EFFECTS.artwork.statement);
  });
});
