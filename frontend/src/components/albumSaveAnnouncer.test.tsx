/** A save's end is said once: by what shows it, or else by the announcer. */
import { afterEach, describe, expect, it } from "vitest";
import { act, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { AlbumSaveAnnouncer } from "@/components/AlbumSaves";
import { ALBUM_SAVES_KEY } from "@/hooks/useAlbumSaves";
import { closeAlbumChanges, openAlbumChanges, resetAlbumChanges } from "@/lib/albumChanges";
import { save } from "@/test/editions";

afterEach(() => resetAlbumChanges());

function mount() {
  const qc = new QueryClient();
  const set = (state: "running" | "partly_saved") =>
    act(async () => {
      qc.setQueryData([...ALBUM_SAVES_KEY, "list"], { saves: [save(state)] });
      // TanStack Query tells its observers on the next turn.
      await new Promise((done) => setTimeout(done, 10));
    });
  qc.setQueryData([...ALBUM_SAVES_KEY, "list"], { saves: [save("running")] });
  render(
    <QueryClientProvider client={qc}>
      <AlbumSaveAnnouncer />
    </QueryClientProvider>,
  );
  return set;
}

const said = () => screen.getByRole("status", { name: "Save progress" });

describe("the announcer of saves", () => {
  it("says a save that ends while nothing shows it", async () => {
    const set = mount();
    await set("partly_saved");
    expect(said()).toHaveTextContent("Night Drive: Partly saved.");
  });

  it("does not repeat afterwards what the open dialog said", async () => {
    const set = mount();
    act(() => openAlbumChanges("a1"));
    await set("partly_saved");
    act(() => closeAlbumChanges());
    expect(said().textContent).toBe("");
  });
});
