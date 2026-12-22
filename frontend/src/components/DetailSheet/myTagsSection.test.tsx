/** The personal-tags picker adds a tag on Enter only for a typed or focused
 *  choice (FR-022). */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

vi.mock("sonner", () => ({ toast: { error: vi.fn(), success: vi.fn() } }));

import MyTagsSection from "./MyTagsSection";

let added: string[];

beforeEach(() => {
  localStorage.clear();
  added = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_url: string, init?: RequestInit) => {
      if (init?.method === "POST") added.push(String(init.body));
      return Response.json({ album_tags: [], track_tags: {} });
    }),
  );
});
afterEach(() => vi.unstubAllGlobals());

function openPicker() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["vocabulary"], {
    vocabulary: [
      { tag: "Christmas", count: 1 },
      { tag: "Instrumental", count: 2 },
    ],
  });
  qc.setQueryData(["album-tags", "a1"], { album_tags: [], track_tags: {} });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <MyTagsSection albumId="a1" tracks={[]} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: /^My Tags/ }));
  fireEvent.click(screen.getByRole("button", { name: "Add tag to all tracks on this album" }));
  return screen.getByPlaceholderText("Search tags…");
}

const enter = (el: Element, over: Record<string, unknown> = {}) => fireEvent.keyDown(el, { key: "Enter", ...over });
const settle = () => new Promise((r) => setTimeout(r, 0));

describe("Enter in the tag picker", () => {
  it.each(["", "   "])("adds nothing with '%s' typed", async (typed) => {
    const field = openPicker();
    fireEvent.change(field, { target: { value: typed } });
    enter(field);
    await settle();
    expect(added).toEqual([]);
  });

  // WebKit ends the composition before the Enter that accepted it: only the
  // key code still says so.
  it.each([{ isComposing: true }, { keyCode: 229 }])("adds nothing while the text is being composed (%o)", async (key) => {
    const field = openPicker();
    fireEvent.change(field, { target: { value: "inst" } });
    enter(field, key);
    await settle();
    expect(added).toEqual([]);
  });

  it("adds the typed match", async () => {
    const field = openPicker();
    fireEvent.change(field, { target: { value: "inst" } });
    enter(field);
    await waitFor(() => expect(added).toHaveLength(1));
    expect(added[0]).toContain("Instrumental");
  });

  it("adds a choice focused by keyboard", async () => {
    openPicker();
    const choice = screen.getByRole("button", { name: /Christmas/ });
    choice.focus();
    expect(document.activeElement).toBe(choice);
    // A button: Enter on it is its click.
    fireEvent.click(choice);
    await waitFor(() => expect(added).toHaveLength(1));
    expect(added[0]).toContain("Christmas");
  });
});
