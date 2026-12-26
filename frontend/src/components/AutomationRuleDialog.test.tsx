/** The preview of the rule and its one activating control (spec 020, FR-003, FR-004). */
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import AutomationRuleDialog from "@/components/AutomationRuleDialog";
import { automationStatus, preview } from "@/test/automation";
import { serveAutomation, type Answer } from "@/test/automationServer";

afterEach(() => vi.unstubAllGlobals());

function Page() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <input aria-label="Search" />
      <button type="button" onClick={() => setOpen(true)}>
        Preview and activate…
      </button>
      <AutomationRuleDialog open={open} onClose={() => setOpen(false)} />
    </>
  );
}

function setup(extra: Record<string, Answer> = {}) {
  const server = serveAutomation({
    "/api/automation/preview": preview(),
    "POST /api/automation/activate": automationStatus({ status: "active" }),
    ...extra,
  });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const invalidate = vi.spyOn(qc, "invalidateQueries");
  render(
    <QueryClientProvider client={qc}>
      <Page />
    </QueryClientProvider>,
  );
  const opener = screen.getByRole("button", { name: "Preview and activate…" });
  const open = async () => {
    opener.focus();
    fireEvent.click(opener);
    const dialog = await screen.findByRole("dialog");
    await within(dialog).findByText(/could be evaluated/);
    return dialog;
  };
  return { ...server, opener, open, invalidate };
}

describe("the automation rule's preview", () => {
  it("shows eligible, exclusions with counts, timing, effects, never, lookups and stops", async () => {
    const { open } = setup();
    const dialog = await open();
    for (const words of [
      /exactly one release fits/i,
      /3 albums in this library could be evaluated/,
      /2 albums already have a confirmed match/,
      /1 album has a rejected match/,
      /1 album is missing/,
      /After each scan you start/,
      /Run now/,
      /confirmed match.*catalog only/i,
      /Writes music files or tags/,
      /Changes artwork/,
      /Renames, moves or deletes/,
      /Replaces or clears a match/,
      /assistant/,
      /MusicBrainz is asked about each album, without a button press/,
      /You pause it/,
      /The database is restored/,
      /library folder changes/,
    ]) {
      expect(dialog).toHaveTextContent(words);
    }
    expect(dialog).not.toHaveTextContent(/have a suggestion you discarded/);
  });

  it("opening it activates nothing", async () => {
    const { open, writes } = setup();
    await open();
    expect(writes()).toEqual([]);
  });

  it("Enter in a text field never activates", async () => {
    const { open, writes } = setup();
    await open();
    const field = document.querySelector("input")!;
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.keyPress(field, { key: "Enter" });
    expect(writes()).toEqual([]);
    expect(within(screen.getByRole("dialog")).queryByRole("textbox")).toBeNull();
  });

  it("only the Activate button does", async () => {
    const { open, writes, sent, invalidate } = setup();
    const dialog = await open();
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(writes()).toEqual([]);
    const again = await open();
    fireEvent.click(within(again).getByRole("button", { name: "Activate for this library" }));
    await waitFor(() => expect(writes()).toEqual(["POST /api/automation/activate"]));
    expect(sent.find((s) => s.method === "POST")!.body).toEqual({ digest: "d1" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(invalidate).not.toHaveBeenCalled();
  });

  it("a changed preview is shown again and not activated", async () => {
    let digest = "d1";
    const { open, writes } = setup({
      "/api/automation/preview": () => preview({ digest }),
      "POST /api/automation/activate": () => {
        digest = "d2";
        return Response.json({ detail: "changed", reason: "preview_changed" }, { status: 409 });
      },
    });
    const dialog = await open();
    fireEvent.click(within(dialog).getByRole("button", { name: "Activate for this library" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(/changed.*then activate/i);
    expect(writes()).toHaveLength(1);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("the text can be scrolled by keyboard", async () => {
    const { open } = setup();
    const dialog = await open();
    expect(within(dialog).getByRole("group", { name: "What the rule does" })).toHaveAttribute("tabindex", "0");
  });

  it("focus returns to the button that opened it", async () => {
    const { open, opener } = setup();
    const dialog = await open();
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(opener));
  });
});
