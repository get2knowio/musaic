/** US4: the collector's own evidence. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/react";

import { ACTION_EFFECTS } from "@/lib/actionEffects";
import { ART, edition, HELD, held, json, LOOK_UP, NOTHING, open, plan, PREVIEW, serve } from "@/test/editions";

afterEach(() => vi.unstubAllGlobals());

const PAIRING = { id: "p", name: "Helper", scopes: [], policy: {}, createdAt: "", lastUsedAt: null, revokedAt: null };
const hint = () => screen.findByRole("textbox", { name: "A hint, such as a catalog number" });
const lookUp = () => screen.getByRole("button", { name: "Look up editions" });

describe("the collector's evidence", () => {
  it("sends the hint only from the lookup button, once", async () => {
    let answer: ((r: Response) => void) | null = null;
    const world = serve({ [HELD]: NOTHING, [LOOK_UP]: () => new Promise<Response>((r) => (answer = r)) });
    open();
    const field = await hint();
    expect(screen.getByText(ACTION_EFFECTS["look-up-editions"].statement)).toBeInTheDocument();
    fireEvent.change(field, { target: { value: "LMP 1" } });
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.keyDown(field, { key: "Enter", isComposing: true, keyCode: 229 });
    fireEvent.blur(field);
    expect(world.sent.filter((s) => s.method !== "GET")).toEqual([]);
    fireEvent.click(lookUp());
    fireEvent.click(lookUp());
    await waitFor(() => expect(lookUp()).toHaveAttribute("aria-disabled", "true"));
    expect(world.calls("POST", "/api/albums/a1/editions/look-up")).toHaveLength(1);
    expect(world.calls("POST", "/api/albums/a1/editions/look-up")[0].body).toEqual({ hint: "LMP 1" });
    answer!(json(held()));
    expect(await screen.findByRole("table", { name: "Editions beside your files" })).toBeInTheDocument();
  });

  it.each([
    [503, "The network is off.", /Can't look up now: The network is off\./],
    [409, "Refused.", /The lookup was refused: Refused\./],
    [500, "Broke.", /The lookup failed: Broke\./],
  ])("says a %i and keeps the editions", async (status, detail, words) => {
    serve({ [HELD]: held(), [LOOK_UP]: json({ detail }, status) });
    open();
    await screen.findByRole("table", { name: "Editions beside your files" });
    fireEvent.click(lookUp());
    expect(await screen.findByText(words)).toBeInTheDocument();
    expect(screen.getByRole("table", { name: "Editions beside your files" })).toBeInTheDocument();
  });

  it("keeps the answer of a lookup left running", async () => {
    let answer: ((r: Response) => void) | null = null;
    const world = serve({ [HELD]: NOTHING, [LOOK_UP]: () => new Promise<Response>((r) => (answer = r)) });
    const view = open();
    await hint();
    fireEvent.click(lookUp());
    await waitFor(() => expect(answer).not.toBeNull());
    view.show(null);
    view.show("a1");
    await waitFor(() => expect(lookUp()).toHaveAttribute("aria-disabled", "true"));
    world.answers[HELD] = held();
    answer!(json(held()));
    expect(await screen.findByRole("table", { name: "Editions beside your files" })).toBeInTheDocument();
  });

  it("holds a cover from a file or an address and shows it in the preview", async () => {
    const world = serve({
      [HELD]: held({ editions: [edition("r1")] }),
      [PREVIEW]: plan("r1", []),
      [ART]: { token: "t1", mime: "image/png", width: 600, height: 600 },
    });
    open();
    const file = new File([new Uint8Array([1])], "sleeve.png", { type: "image/png" });
    fireEvent.change(await screen.findByLabelText("Cover from a file"), { target: { files: [file] } });
    expect(await screen.findByText(/Supplied by you: 600 × 600/)).toBeInTheDocument();
    // Approving writes it, so the dialog must not say it never is.
    expect(screen.getByText(/written only if you approve it/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /See the changes/ }));
    await waitFor(() =>
      expect(world.calls("POST", "/api/albums/a1/editions/preview")[0]?.body).toEqual({ release_id: "r1", staged_art: "t1" }),
    );
  });

  it("shows why an address was refused", async () => {
    const world = serve({ [HELD]: held(), [ART]: json({ detail: "The address must be an https URL." }, 422) });
    open();
    const address = await screen.findByRole("textbox", { name: "Cover from a web address" });
    fireEvent.change(address, { target: { value: "http://example.test/a.jpg" } });
    fireEvent.keyDown(address, { key: "Enter" });
    expect(world.sent.filter((s) => s.method !== "GET")).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Use this address" }));
    expect(await screen.findByText("The address must be an https URL.")).toBeInTheDocument();
  });

  it("offers an assistant only when one is connected, and asks only from its own button", async () => {
    const world = serve({
      [HELD]: NOTHING,
      "GET /api/agent/pairings": [PAIRING],
      "GET /api/ai/jobs": [],
      "GET /api/research/work": [],
    });
    open();
    fireEvent.change(await hint(), { target: { value: "LMP 1" } });
    expect(await screen.findByText(/sends a research request for this album, with any hint/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Ask your assistant…" }));
    const asking = await screen.findByRole("dialog", { name: "Suggest metadata fixes" });
    expect(asking.querySelector("textarea")!.value).toBe("LMP 1");
    expect(world.sent.filter((s) => s.method !== "GET")).toEqual([]);
  });
});
