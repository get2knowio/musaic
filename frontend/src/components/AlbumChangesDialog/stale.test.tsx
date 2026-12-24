/** US5: a preview that no longer describes the album says so and stays put. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";

import { MockEventSource } from "@/test/setup";
import { change, edition, HELD, held, LOOK_UP, open, plan, PREVIEW, serve } from "@/test/editions";

afterEach(() => vi.unstubAllGlobals());

const PLAN = plan("r1", [change("a", { new: "First value" }), change("b", { field: "year", old: "1998", new: "1999" })]);
const emit = (name: string, data: object = {}) => act(() => MockEventSource.last!.emit(name, data));
const banner = () => screen.findByText(/The album has changed since this was worked out/);
const said = () => screen.getByRole("status", { name: "Comparison status" }).textContent;

async function preview() {
  const row = (await screen.findByRole("rowheader", { name: /1999/ })).closest("tr")!;
  fireEvent.click(within(row).getByRole("button", { name: /See the changes/ }));
  await screen.findByText("First value");
}

describe("a stale preview", () => {
  it("says what to do, keeps its rows and asks for nothing", async () => {
    const world = serve({ [HELD]: held(), [PREVIEW]: PLAN });
    open();
    await preview();
    await waitFor(() => expect(said()).toMatch(/Preview ready/));
    const before = world.sent.length;
    emit("AlbumTagsChanged", { album_id: "a1" });
    expect(await banner()).toBeInTheDocument();
    expect(screen.getByText("First value")).toBeInTheDocument();
    expect(said()).toMatch(/out of date/);
    for (const box of screen.getAllByRole("checkbox")) expect(box).toBeDisabled();
    expect(world.sent.slice(before).filter((s) => s.url.includes("/editions"))).toEqual([]);
  });

  it("Refresh derives it again and keeps the edition", async () => {
    const world = serve({ [HELD]: held(), [PREVIEW]: PLAN });
    open();
    await preview();
    emit("AlbumTagsChanged", { album_id: "a1" });
    world.answers[PREVIEW] = plan("r1", [change("a", { new: "Second value" })], { derived_from: "d2" });
    fireEvent.click(await screen.findByRole("button", { name: "Refresh" }));
    expect(await screen.findByText("Second value")).toBeInTheDocument();
    expect(screen.queryByText(/has changed since/)).toBeNull();
  });

  it("Refresh returns to the comparison when the edition is no longer held", async () => {
    const world = serve({ [HELD]: held(), [PREVIEW]: PLAN });
    open();
    await preview();
    emit("AlbumCoverChanged", { album_id: "a1" });
    world.answers[HELD] = held({ editions: [edition("r9")], revision: 2 });
    fireEvent.click(await screen.findByRole("button", { name: "Refresh" }));
    expect(await screen.findByText(/That edition is no longer held/)).toBeInTheDocument();
    expect(screen.getByRole("table", { name: "Editions beside your files" })).toBeInTheDocument();
  });

  it("a tick answered from another state marks it stale and changes nothing shown", async () => {
    const world = serve({ [HELD]: held(), [PREVIEW]: PLAN });
    open();
    await preview();
    world.answers[PREVIEW] = plan("r1", [change("a", { new: "Sneaked value" })], { derived_from: "d9" });
    fireEvent.click(screen.getByRole("checkbox", { name: /year/i }));
    expect(await banner()).toBeInTheDocument();
    expect(screen.getByText("First value")).toBeInTheDocument();
    expect(screen.queryByText("Sneaked value")).toBeNull();
  });

  it("a scan that changed nothing leaves it current; one that did marks it", async () => {
    const world = serve({ [HELD]: held(), [PREVIEW]: PLAN });
    open();
    await preview();
    const posts = () => world.calls("POST", "/api/albums/a1/editions/preview").length;
    const before = posts();
    emit("LibraryScanCompleted");
    await waitFor(() => expect(posts()).toBe(before + 1));
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByText(/has changed since/)).toBeNull();
    world.answers[PREVIEW] = plan("r1", [change("a", { new: "Sneaked value" })], { derived_from: "d9" });
    emit("LibraryScanCompleted");
    expect(await banner()).toBeInTheDocument();
    expect(screen.queryByText("Sneaked value")).toBeNull();
  });

  it("a new lookup marks an open preview stale", async () => {
    const world = serve({ [HELD]: held(), [PREVIEW]: PLAN, [LOOK_UP]: held({ revision: 2 }) });
    open();
    await preview();
    world.answers[HELD] = held({ revision: 2 });
    fireEvent.click(screen.getByRole("button", { name: "Look up editions" }));
    expect(await banner()).toBeInTheDocument();
  });

  it("an album that goes Missing offers no changes", async () => {
    const world = serve({ [HELD]: held(), [PREVIEW]: PLAN });
    open();
    await preview();
    world.answers[HELD] = held({ presence: "missing" });
    world.answers[PREVIEW] = plan("r1", [], { presence: "missing", derived_from: "d3" });
    emit("AlbumMarkedMissing", { album_id: "a1" });
    fireEvent.click(await screen.findByRole("button", { name: "Refresh" }));
    expect(await screen.findByText(/so no changes are offered/)).toBeInTheDocument();
    expect(screen.queryByRole("checkbox")).toBeNull();
  });

  it("follows a rename, marked stale", async () => {
    const world = serve({ [HELD]: held(), [PREVIEW]: PLAN });
    open();
    await preview();
    emit("AlbumRenamed", { old_album_id: "a1", new_album_id: "b1" });
    expect(await banner()).toBeInTheDocument();
    world.answers["GET /api/albums/b1/editions"] = held({ album_id: "b1" });
    world.answers["POST /api/albums/b1/editions/preview"] = plan("r1", [change("a", { new: "After rename" })], {
      album_id: "b1",
      derived_from: "d4",
    });
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByText("After rename")).toBeInTheDocument();
  });

  it("a Refresh that fails leaves it out of date: the album was removed", async () => {
    const world = serve({ [HELD]: held(), [PREVIEW]: PLAN });
    open();
    await preview();
    emit("AlbumDeleted", { album_id: "a1" });
    delete world.answers[HELD];
    delete world.answers[PREVIEW];
    fireEvent.click(await screen.findByRole("button", { name: "Refresh" }));
    expect(await screen.findByText(/The editions could not be read/)).toBeInTheDocument();
    expect(await banner()).toBeInTheDocument();
    expect(said()).toMatch(/out of date/);
    for (const box of screen.getAllByRole("checkbox")) expect(box).toBeDisabled();
  });

  it("a Refresh whose changes can't be worked out does not show the old ones as current", async () => {
    const world = serve({ [HELD]: held(), [PREVIEW]: PLAN });
    open();
    await preview();
    emit("AlbumTagsChanged", { album_id: "a1" });
    delete world.answers[PREVIEW];
    fireEvent.click(await screen.findByRole("button", { name: "Refresh" }));
    expect(await screen.findByText(/The changes could not be worked out/)).toBeInTheDocument();
    expect(await banner()).toBeInTheDocument();
    for (const box of screen.getAllByRole("checkbox")) expect(box).toBeDisabled();
  });

  it("says a failure to work out the changes", async () => {
    serve({ [HELD]: held() });
    open();
    const row = (await screen.findByRole("rowheader", { name: /1999/ })).closest("tr")!;
    fireEvent.click(within(row).getByRole("button", { name: /See the changes/ }));
    await waitFor(() => expect(said()).toMatch(/could not be worked out/));
  });
});
