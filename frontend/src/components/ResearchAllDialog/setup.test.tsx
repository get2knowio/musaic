/** Setup inside the preview (spec 017): the ticks and hint stay, and only Send queues. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";

import { resetResearchRuns } from "@/lib/researchRuns";
import type { AssistantReadiness } from "@/lib/api";
import type { ResearchAllPreview, ResearchChanges } from "@/lib/types";
import {
  assistant,
  dialog,
  finished,
  preview,
  refusal,
  renderDialog,
  row,
  sendButton,
  type Options,
} from "./harness";

afterEach(() => {
  resetResearchRuns();
  vi.unstubAllGlobals();
});

const json = (body: unknown) => new Response(JSON.stringify(body), { headers: { "content-type": "application/json" } });
const THREE = [row("a", "identification"), row("b", "identification"), row("c", "identification")];

const nobody = (over: Partial<ResearchAllPreview> = {}) =>
  preview({ rows: THREE, assistants: [], confirmable: false, not_confirmable_reason: "no_assistant", ...over });

const changes = (over: Partial<ResearchChanges> = {}): ResearchChanges => ({
  comparable: true,
  no_longer_listed: { count: 0, names: [], ids: [] },
  newly_listed: { count: 0, names: [] },
  renamed: [],
  rows: [],
  ...over,
});

/** The assistants' routes over a list that a grant or a creation changes. */
function agents(list: Partial<AssistantReadiness>[] = []) {
  const state = list.map((a) => ({
    id: "p1",
    name: "Helper",
    setup: "authenticated",
    listening: { state: "never" },
    missingRights: [],
    eligible: true,
    ...a,
  }));
  return (url: string): Response => {
    if (url === "/api/agent/research-readiness") return json({ assistants: state });
    if (url.endsWith("/research-rights")) {
      state[0]!.eligible = true;
      state[0]!.missingRights = [];
      return json({ id: state[0]!.id });
    }
    if (url === "/api/agent/pairings") {
      state.push({ ...state[0]!, id: "p_new", name: "Fresh", setup: "added", listening: { state: "never" }, missingRights: [], eligible: true });
      return json({ id: "p_new", name: "Fresh", connect: { command: "musaic-cli", args: ["setup"] } });
    }
    return json({ route: "none", bundleSupported: false, claudeFound: false });
  };
}

const LACKING = { eligible: false, missingRights: ["proposal.submit" as const] };

/** What the `AgentStateChanged(pairings)` event does in the app. */
const assistantsChanged = (view: ReturnType<typeof renderDialog>) =>
  act(() => view.qc.invalidateQueries({ queryKey: ["agent", "research-readiness"] }));

const connectButton = () => screen.getByRole("button", { name: "Connect an assistant" });
const setupHeading = () => screen.queryByRole("heading", { name: "Connect an assistant" });
const tickOf = (id: string) => screen.getByRole("checkbox", { name: `Ask about Title ${id} — Artist ${id}` });
const hintBox = () => screen.getByRole("textbox", { name: /Hint for the assistant/ });
const SELECTED: Options = { scope: { kind: "selected", album_ids: ["a", "b", "c"] } };

async function openSetup(options: Options) {
  const view = renderDialog(options);
  await screen.findByText("No assistant can take work.");
  fireEvent.click(connectButton());
  await screen.findByRole("heading", { name: "Connect an assistant" });
  return view;
}

async function grantAndReturn(view: ReturnType<typeof renderDialog>) {
  fireEvent.click(await screen.findByRole("button", { name: "Grant to Helper" }));
  await waitFor(() => expect(view.sent.some((s) => s.url.endsWith("/research-rights"))).toBe(true));
  await assistantsChanged(view);
  const back = screen.getByRole("button", { name: "Show the preview again" });
  await waitFor(() => expect(back).toBeEnabled());
  fireEvent.click(back);
}

describe("setup from the preview", () => {
  it("is offered where no assistant can take work, with the comparison for one album", async () => {
    const view = renderDialog({ scope: { kind: "album", album_id: "a" }, previews: [nobody({ rows: [THREE[0]!] })] });
    await screen.findByText("No assistant can take work.");
    expect(connectButton()).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Compare editions" }));
    expect(view.onCompare).toHaveBeenCalledWith("a");
  });

  it("shows a new preview of the same scope, ticks and hint, says what changed, and queues only on Send", async () => {
    const after = preview({
      preview_id: "two",
      rows: [...THREE.slice(0, 2), row("d", "identification")],
      changes: changes({
        no_longer_listed: { count: 1, names: ["Artist c - Title c"], ids: ["c"] },
        newly_listed: { count: 1, names: ["Artist d - Title d"] },
      }),
    });
    const view = renderDialog({ ...SELECTED, previews: [nobody(), after], agent: agents([LACKING]), confirms: [finished()] });
    await screen.findByText("No assistant can take work.");
    fireEvent.click(tickOf("b"));
    fireEvent.click(tickOf("c"));
    fireEvent.change(hintBox(), { target: { value: "the 1990 pressing" } });
    fireEvent.click(connectButton());
    await grantAndReturn(view);

    const said = await screen.findByText(/Since the earlier preview/, { ignore: "[data-research-status]" });
    expect(said).toHaveTextContent("1 album is no longer listed (Artist c - Title c).");
    expect(said).toHaveTextContent("1 album is newly listed (Artist d - Title d).");
    const [first, second] = view.previews();
    expect(second!.body.scope).toEqual(first!.body.scope);
    expect(second!.body.compare_with).toBe("one");
    expect(tickOf("a")).toBeChecked();
    expect(tickOf("b")).not.toBeChecked();
    expect(screen.getByText("2 albums, 2 requests")).toBeInTheDocument();
    expect(hintBox()).toHaveValue("the 1990 pressing");
    // The button that opened setup is gone: focus is on what changed.
    expect(said).toHaveFocus();
    expect(view.confirmations()).toEqual([]);
    fireEvent.click(sendButton());
    await waitFor(() => expect(view.confirmations()).toHaveLength(1));
    expect(view.confirmations()[0]!.body).toEqual({ preview_id: "two", removed: ["b"], hint: "the 1990 pressing" });
  });

  it("counts out an unticked album outside the window as it is now", async () => {
    // "c" is no longer in the rows shown, and by now has two questions.
    const now = row("c", "identification", "artwork");
    const after = preview({
      preview_id: "two",
      rows: THREE.slice(0, 2),
      albums: 3,
      questions: { identification: 3, metadata: 0, artwork: 1 },
      changes: changes({ rows: [now] }),
    });
    const view = renderDialog({ ...SELECTED, previews: [nobody(), after], agent: agents([LACKING]) });
    await screen.findByText("No assistant can take work.");
    fireEvent.click(tickOf("c"));
    fireEvent.click(connectButton());
    await grantAndReturn(view);
    await screen.findByText(/Since the earlier preview/, { ignore: "[data-research-status]" });
    expect(view.previews()[1]!.body.rows_of).toEqual(["c"]);
    // Without "c": two identifications, not the three its old row would leave.
    expect(screen.getByText("2 albums, 2 requests")).toBeInTheDocument();
  });

  it("follows a renamed album with its tick and says when nothing can be compared", async () => {
    const renamed = preview({
      preview_id: "two",
      rows: [THREE[0]!, row("b2", "identification")],
      changes: changes({ renamed: [{ from: "b", to: "b2" }] }),
    });
    const view = renderDialog({
      previews: [nobody({ rows: THREE.slice(0, 2) }), renamed],
      agent: agents([LACKING]),
    });
    await screen.findByText("No assistant can take work.");
    fireEvent.click(tickOf("b"));
    fireEvent.click(connectButton());
    await grantAndReturn(view);
    await screen.findByText(/Since the earlier preview: the same albums are listed/, { ignore: "[data-research-status]" });
    expect(tickOf("b2")).not.toBeChecked();
  });

  it("says when the first preview is no longer held to compare with", async () => {
    const after = preview({ preview_id: "two", rows: THREE, changes: changes({ comparable: false }) });
    const view = await openSetup({ previews: [nobody(), after], agent: agents([LACKING]) });
    await grantAndReturn(view);
    expect(
      await screen.findByText(/no longer held, so what changed cannot be said/, { ignore: "[data-research-status]" }),
    ).toBeInTheDocument();
  });

  it("says the ticks are gone when they cannot be carried over", async () => {
    const after = preview({ preview_id: "two", rows: THREE, changes: changes({ comparable: false }) });
    const view = renderDialog({ previews: [nobody(), after], agent: agents([LACKING]) });
    await screen.findByText("No assistant can take work.");
    fireEvent.click(tickOf("b"));
    fireEvent.click(connectButton());
    await grantAndReturn(view);
    const said = await screen.findByText(/no longer held/, { ignore: "[data-research-status]" });
    expect(said).toHaveTextContent("The albums you took out are listed again.");
    expect(tickOf("b")).toBeChecked();
  });

  it("returns to the first preview on Cancel, and says a created assistant stays", async () => {
    const view = await openSetup({ previews: [nobody()], agent: agents() });
    const form = await screen.findByRole("form", { name: "Add an assistant" });
    fireEvent.change(within(form).getByLabelText("Assistant name"), { target: { value: "Fresh" } });
    fireEvent.click(within(form).getByRole("button", { name: "Add assistant" }));
    await screen.findByText("musaic-cli setup");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(await screen.findByText(/Fresh stays in Settings/)).toBeInTheDocument();
    expect(screen.getByText("3 albums, 3 requests")).toBeInTheDocument();
    expect(view.previews()).toHaveLength(1);
    expect(view.confirmations()).toEqual([]);
    expect(view.onClose).not.toHaveBeenCalled();
  });

  it("goes back one step on Escape, with focus on the heading and then on the button", async () => {
    const view = await openSetup({ previews: [nobody()], agent: agents([LACKING]) });
    await waitFor(() => expect(setupHeading()).toHaveFocus());
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    await waitFor(() => expect(setupHeading()).toBeNull());
    expect(view.onClose).not.toHaveBeenCalled();
    expect(connectButton()).toHaveFocus();
    // And from there it closes, as before.
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    expect(view.onClose).toHaveBeenCalled();
  });

  it("refuses in words when the assistant was revoked before Send, and offers setup again", async () => {
    renderDialog({
      previews: [preview({ rows: THREE }), nobody({ preview_id: "two", changes: changes() })],
      confirms: [refusal(409, "The assistants that may take work changed.")],
    });
    await screen.findByText("3 albums, 3 requests");
    fireEvent.click(sendButton());
    expect(await screen.findByText(/Nothing was sent/, { ignore: "[data-research-status]" })).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Connect an assistant" })).toBeInTheDocument();
  });

  it("offers a new preview with the ticks kept when another window changed the assistants", async () => {
    const view = renderDialog({
      previews: [
        preview({ rows: THREE, assistants: [assistant("helper")] }),
        preview({ preview_id: "two", rows: THREE, changes: changes() }),
      ],
      confirms: [refusal(409, "The assistants that may take work changed."), finished()],
    });
    await screen.findByText("3 albums, 3 requests");
    fireEvent.click(tickOf("b"));
    fireEvent.click(sendButton());
    await screen.findByText(/Nothing was sent/, { ignore: "[data-research-status]" });
    await waitFor(() => expect(view.previews()).toHaveLength(2));
    expect(view.previews()[1]!.body.compare_with).toBe("one");
    await waitFor(() => expect(sendButton()).toBeEnabled());
    expect(tickOf("b")).not.toBeChecked();
    expect(dialog()).not.toHaveTextContent("listed again");
    fireEvent.click(sendButton());
    await waitFor(() => expect(view.confirmations()).toHaveLength(2));
    expect(view.confirmations()[1]!.body).toMatchObject({ preview_id: "two", removed: ["b"] });
  });
});
