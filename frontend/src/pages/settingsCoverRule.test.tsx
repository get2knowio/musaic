/** The cover rule in Settings (spec 021): each state in words, with only the actions that apply. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

import CleanupModePanel from "@/pages/SettingsCleanupMode";
import { afterScanStatus } from "@/test/researchAfterScan";
import { automationStatus } from "@/test/automation";
import { serveAutomation, type Answer } from "@/test/automationServer";
import { coverPreview, coverStatus } from "@/test/covers";
import type { CoverRuleStatus } from "@/lib/types";

vi.mock("sonner", () => ({ toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() }) }));
afterEach(() => vi.unstubAllGlobals());

function setup(statuses: CoverRuleStatus[], extra: Record<string, Answer> = {}) {
  const queue = [...statuses];
  const server = serveAutomation({
    "/api/research/after-scan": afterScanStatus(),
    "/api/research/batches": [],
    "/api/automation": automationStatus(),
    "/api/automation/runs": { runs: [] },
    "/api/cover-rule": () => (queue.length > 1 ? queue.shift()! : queue[0]!),
    "/api/cover-rule/runs": { runs: [] },
    "/api/cover-rule/preview": coverPreview(),
    "POST /api/cover-rule/activate": coverStatus({ state: "active" }),
    "POST /api/cover-rule/pause": coverStatus({ state: "paused" }),
    "POST /api/cover-rule/resume": coverStatus({ state: "active" }),
    "POST /api/cover-rule/deactivate": coverStatus(),
    "/api/settings": { cleanup_mode: statuses[0]!.mode },
    ...extra,
  });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const invalidate = vi.spyOn(qc, "invalidateQueries");
  qc.setQueryData(["settings"], { cleanup_mode: statuses[0]!.mode });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <CleanupModePanel />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return { ...server, qc, invalidate };
}

const block = () => screen.getByRole("region", { name: "Cover rule" });
const buttons = () =>
  within(block())
    .queryAllByRole("button")
    .map((b) => b.textContent);
const says = (words: RegExp) => waitFor(() => expect(block()).toHaveTextContent(words));

describe("the cover rule in Settings", () => {
  it("off: says nothing happens and offers the preview only", async () => {
    setup([coverStatus()]);
    await says(/Off\. No list is prepared/i);
    expect(block()).toHaveTextContent(/files change only when you approve a list/i);
    expect(buttons()).toEqual(["Preview and turn on…"]);
  });

  it("active: prepare a list, pause and turn off; a waiting list is offered", async () => {
    setup([coverStatus({ state: "active", activatedAt: "2030-01-02T10:00:00Z", lists: ["c1"] })]);
    await says(/On since/);
    expect(buttons()).toEqual(["Review the waiting list…", "Pause", "Prepare a list now…", "Turn off"]);
  });

  it("paused: resume and turn off", async () => {
    setup([coverStatus({ state: "paused" })]);
    await says(/Paused\./);
    expect(buttons()).toEqual(["Resume", "Turn off"]);
  });

  it.each([
    ["restored", /database was restored/],
    ["library_changed", /library folder changed/],
    ["mode_changed", /changed to Manual/],
    ["rule_changed", /rule changed/],
  ] as const)("lapsed (%s): says why and asks for the preview again", async (reason, why) => {
    setup([coverStatus({ state: "lapsed", reason })]);
    await says(why);
    expect(buttons()).toEqual(["Preview and turn on…"]);
  });

  it("unavailable in Manual: says why and offers nothing", async () => {
    setup([coverStatus({ state: "unavailable", reason: "manual", mode: "manual" })]);
    await says(/Unavailable in Manual mode/i);
    expect(buttons()).toEqual([]);
  });

  it("unreadable: inactive, and turning on records it anew", async () => {
    setup([coverStatus({ state: "unreadable" })]);
    await says(/could not be read/i);
    expect(buttons()).toEqual(["Preview and turn on…"]);
  });

  it("shows what is kept to restore from", async () => {
    setup([coverStatus({ state: "active", recovery: { bytes: 2048, runs: 1 } })]);
    await says(/2\.0 KB for 1 run/);
  });

  it("the preview names what qualifies, the recovery folder and every reason, and activates by its digest", async () => {
    const { sent, invalidate } = setup([coverStatus()]);
    fireEvent.click(await within(block()).findByRole("button", { name: "Preview and turn on…" }));
    const dialog = await screen.findByRole("dialog");
    await within(dialog).findByText("/config/cover-runs");
    for (const words of [
      /front image of exactly that release/i,
      /every track/i,
      /cover\.jpg/,
      /Writes no file before you approve/i,
      /A track already carries a picture\./,
      /The folder already has a cover, folder or front image\./,
      /Not every change can be restored/i,
      /only prepares lists/i,
    ]) {
      expect(dialog).toHaveTextContent(words);
    }
    expect(sent.filter((s) => s.method === "POST")).toEqual([]);
    fireEvent.click(within(dialog).getByRole("button", { name: "Turn on for this library" }));
    await waitFor(() =>
      expect(sent.find((s) => s.url === "/api/cover-rule/activate")?.body).toEqual({ digest: "d1" }),
    );
    expect(invalidate).not.toHaveBeenCalled();
  });

  it("Enter in the preview activates nothing and the dialog gives the focus back", async () => {
    const { writes } = setup([coverStatus()]);
    const opener = await within(block()).findByRole("button", { name: "Preview and turn on…" });
    opener.focus();
    fireEvent.click(opener);
    const dialog = await screen.findByRole("dialog");
    await within(dialog).findByText("/config/cover-runs");
    fireEvent.keyDown(document.activeElement!, { key: "Enter" });
    expect(writes()).toEqual([]);
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    await waitFor(() => expect(document.activeElement).toBe(opener));
  });

  it("a changed rule is read again and asked again", async () => {
    let n = 0;
    setup([coverStatus()], {
      "/api/cover-rule/preview": () => coverPreview({ digest: `d${++n}` }),
      "POST /api/cover-rule/activate": Response.json({ detail: "changed", reason: "rule_changed" }, { status: 409 }),
    });
    fireEvent.click(await within(block()).findByRole("button", { name: "Preview and turn on…" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(await within(dialog).findByRole("button", { name: "Turn on for this library" }));
    await within(dialog).findByText(/has changed\. Read it again/i);
    await waitFor(() => expect(n).toBe(2));
  });

  it("focus stays in the section after Pause, Resume and Turn off", async () => {
    const { qc } = setup([
      coverStatus({ state: "active" }),
      coverStatus({ state: "paused" }),
      coverStatus({ state: "active" }),
      coverStatus(),
    ]);
    const refresh = () => act(() => qc.refetchQueries({ queryKey: ["cover-rule"] }));
    for (const [name, words] of [
      ["Pause", /Paused\./],
      ["Resume", /On\./],
      ["Turn off", /Off\./],
    ] as const) {
      const button = await within(block()).findByRole("button", { name });
      button.focus();
      fireEvent.click(button);
      await refresh();
      await says(words);
      await waitFor(() => expect(block().contains(document.activeElement)).toBe(true));
    }
  });
});
