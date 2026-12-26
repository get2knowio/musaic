/** The preview: what would be asked, what is left out, and that opening asks nothing else. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";

import { resetResearchRuns } from "@/lib/researchRuns";
import { dialog, preview, renderDialog, row, sendButton } from "./harness";

afterEach(() => {
  resetResearchRuns();
  vi.unstubAllGlobals();
});

const twoQuestions = () => preview({ rows: [row("a", "metadata", "artwork")] });

describe("the preview", () => {
  it("counts albums and questions by kind: one album with two questions is one album, two requests", async () => {
    renderDialog({ previews: [twoQuestions()] });
    expect(await screen.findByText("1 album, 2 requests")).toBeInTheDocument();
    const kinds = screen.getByRole("list", { name: "Requests by kind" });
    expect(within(kinds).getAllByRole("listitem").map((li) => li.textContent)).toEqual([
      "1 to correct metadata",
      "1 to find a cover",
    ]);
    const albums = screen.getByRole("list", { name: "Albums to ask about" });
    expect(within(albums).getByRole("listitem")).toHaveTextContent("Title a — Artist a");
    expect(sendButton()).toHaveTextContent("Send 2 requests");
    expect(dialog()).toHaveTextContent("No file, tag, cover or stored match is changed.");
  });

  it("says how many are already requested and sends only the rest", async () => {
    const rows = [row("a", "identification"), row("b", "identification")];
    rows[1]!.questions[0]!.already_requested = true;
    renderDialog({ previews: [preview({ rows, already_requested: 1 })] });
    // The header and the button name different numbers, so the header says why.
    expect(await screen.findByText("2 albums, 2 requests, 1 of them already requested")).toBeInTheDocument();
    expect(dialog()).toHaveTextContent("1 is already requested and is not asked again.");
    expect(sendButton()).toHaveTextContent("Send 1 request");
  });

  it("groups what is left out by reason, with counts and what each means", async () => {
    renderDialog({
      previews: [
        preview({
          exclusions: [
            { reason: "missing", albums: 2, sample: [{ album_id: "m", title: "Gone One" }] },
            { reason: "awaiting_approval", albums: 1, sample: [{ album_id: "s", title: "Suggested" }] },
          ],
        }),
      ],
    });
    const list = await screen.findByRole("list", { name: "Left out" });
    const items = within(list).getAllByRole("listitem");
    expect(items[0]).toHaveTextContent("2 albums: the folder is missing");
    expect(items[0]).toHaveTextContent("Gone One and 1 more");
    expect(items[1]).toHaveTextContent("1 album: a suggestion is already waiting for your approval");
  });

  it("says how a lookup is started when nothing has been looked up", async () => {
    renderDialog({
      previews: [
        preview({
          rows: [],
          confirmable: false,
          not_confirmable_reason: "nothing_eligible",
          exclusions: [{ reason: "no_attempt", albums: 40, sample: [{ album_id: "a", title: "Title a" }] }],
        }),
      ],
    });
    expect(await screen.findByText("There is nothing to ask.")).toBeInTheDocument();
    expect(dialog()).toHaveTextContent("40 albums: not looked up yet");
    expect(dialog()).toHaveTextContent("Identify all");
    expect(dialog()).toHaveTextContent("also saves the matches it finds");
    expect(screen.queryByRole("button", { name: /^Send \d/ })).toBeNull();
  });

  it("draws a window of thousands of albums and pages through them", async () => {
    const rows = Array.from({ length: 100 }, (_, i) => row(`r${i}`, "identification"));
    const view = renderDialog({
      previews: [
        preview({ rows, albums: 3000, questions: { identification: 3000, metadata: 0, artwork: 0 } }),
      ],
    });
    expect(await screen.findByText("3000 albums, 3000 requests")).toBeInTheDocument();
    expect(within(screen.getByRole("list", { name: "Albums to ask about" })).getAllByRole("listitem")).toHaveLength(100);
    expect(dialog()).toHaveTextContent("Albums 1–100 of 3000");
    fireEvent.click(screen.getByRole("button", { name: "Next albums" }));
    await waitFor(() => expect(view.previews().at(-1)!.body.offset).toBe(100));
  });

  it("changes the counts when an album is unticked, and sends it as removed", async () => {
    const view = renderDialog({
      previews: [preview({ rows: [row("a", "metadata", "artwork"), row("b", "identification")] })],
    });
    expect(await screen.findByText("2 albums, 3 requests")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("checkbox", { name: "Ask about Title a — Artist a" }));
    expect(screen.getByText("1 album, 1 request")).toBeInTheDocument();
    fireEvent.click(sendButton());
    await waitFor(() => expect(view.confirmations()).toHaveLength(1));
    expect(view.confirmations()[0]!.body).toEqual({ preview_id: "one", removed: ["a"], hint: null });
  });

  it("opening sends one preview and nothing else", async () => {
    const view = renderDialog({ scope: { kind: "selected", album_ids: ["a", "b"] } });
    await screen.findByText("1 album, 1 request");
    // Beside it, only reads: whether research after scans can be offered.
    expect(view.sent.filter((s) => s.url !== "/api/research/after-scan")).toEqual([
      { url: "/api/research/preview", body: { scope: { kind: "selected", album_ids: ["a", "b"] }, offset: 0, limit: 100 } },
    ]);
  });

  /** Page 2 of 250 albums; `ids` are the lists the pages are answered from. */
  const paged = (ids: string[], albums = 250) => {
    const rows = Array.from({ length: 100 }, (_, i) => row(`r${i}`, "identification"));
    const of = (preview_id: string, n: number, total: number) =>
      preview({ preview_id, rows: rows.slice(0, n), albums: total, questions: { identification: total, metadata: 0, artwork: 0 } });
    return [of(ids[0]!, 100, 250), of(ids[1]!, Math.min(100, Math.max(0, albums - 100)), albums), of(ids[2]!, Math.min(100, albums), albums)];
  };

  it("says, for all to see, that the list changed and that a tick was lost, and starts from its top", async () => {
    const view = renderDialog({ previews: paged(["one", "two", "two"]) });
    expect(await screen.findByText("250 albums, 250 requests")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("checkbox", { name: "Ask about Title r3 — Artist r3" }));
    expect(screen.getByText("249 albums, 249 requests")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Next albums" }));
    const said = await screen.findByText(/The list changed/, { ignore: "[data-research-status]" });
    expect(said).toHaveTextContent("The albums you took out are listed again.");
    await waitFor(() => expect(view.previews().map((p) => p.body.offset)).toEqual([0, 100, 0]));
    expect(await screen.findByText("250 albums, 250 requests")).toBeInTheDocument();
    expect(dialog()).toHaveTextContent("Albums 1–100 of 250");
  });

  it("does not strand the collector past the end of a list that got shorter", async () => {
    renderDialog({ previews: paged(["one", "two", "two"], 40) });
    await screen.findByText("250 albums, 250 requests");
    fireEvent.click(screen.getByRole("button", { name: "Next albums" }));
    expect(await screen.findByText("40 albums, 40 requests")).toBeInTheDocument();
    await waitFor(() => expect(screen.getAllByRole("checkbox")).toHaveLength(40));
  });

  it("says nothing of a change while the pages come from one list", async () => {
    renderDialog({ previews: paged(["one", "one", "one"]) });
    await screen.findByText("250 albums, 250 requests");
    fireEvent.click(screen.getByRole("button", { name: "Next albums" }));
    await waitFor(() => expect(dialog()).toHaveTextContent("Albums 101–200 of 250"));
    expect(dialog()).not.toHaveTextContent("The list changed");
  });

  it("goes back by whole pages from a short last page", async () => {
    const [first, , third] = paged(["one", "one", "one"]);
    const last = preview({ ...third!, rows: third!.rows.slice(0, 50) });
    const view = renderDialog({ previews: [first!, first!, last, first!] });
    await screen.findByText("250 albums, 250 requests");
    for (const from of [101, 201]) {
      await waitFor(() => expect(screen.getByRole("button", { name: "Next albums" })).toBeEnabled());
      fireEvent.click(screen.getByRole("button", { name: "Next albums" }));
      await waitFor(() => expect(dialog()).toHaveTextContent(`Albums ${from}–`));
    }
    await waitFor(() => expect(dialog()).toHaveTextContent("Albums 201–250 of 250"));
    fireEvent.click(screen.getByRole("button", { name: "Previous albums" }));
    await waitFor(() => expect(view.previews()).toHaveLength(4));
    expect(view.previews()[3]!.body.offset).toBe(100);
  });
});
