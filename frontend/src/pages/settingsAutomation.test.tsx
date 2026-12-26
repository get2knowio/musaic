/** The automation rule in Settings (spec 020): each state in words, with only the actions that apply. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

import CleanupModePanel from "@/pages/SettingsCleanupMode";
import { afterScanStatus } from "@/test/researchAfterScan";
import { automationStatus, preview, run } from "@/test/automation";
import { serveAutomation, type Answer } from "@/test/automationServer";
import type { AutomationStatus } from "@/lib/types";

vi.mock("sonner", () => ({ toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() }) }));
afterEach(() => vi.unstubAllGlobals());

function setup(statuses: AutomationStatus[], extra: Record<string, Answer> = {}) {
  const queue = [...statuses];
  const server = serveAutomation({
    "/api/research/after-scan": afterScanStatus(),
    "/api/research/batches": [],
    "/api/automation": () => (queue.length > 1 ? queue.shift()! : queue[0]!),
    "/api/automation/runs": { runs: [] },
    "/api/automation/preview": preview(),
    "POST /api/automation/pause": automationStatus({ status: "paused" }),
    "POST /api/automation/resume": automationStatus({ status: "active" }),
    "POST /api/automation/deactivate": automationStatus(),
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

const block = () => screen.getByRole("region", { name: "Automation rule" });
const buttons = () =>
  within(block())
    .queryAllByRole("button")
    .map((b) => b.textContent);
const says = (words: RegExp) => waitFor(() => expect(block()).toHaveTextContent(words));

describe("the automation rule in Settings", () => {
  it("off: says the mode is needed and offers nothing", async () => {
    setup([automationStatus({ mode: "assisted", status: "off" })]);
    await says(/Off\. Choose Intelligent automation above/i);
    expect(buttons()).toEqual([]);
  });

  it("not activated: offers the preview only", async () => {
    setup([automationStatus()]);
    await says(/Not activated\. Musaic behaves as in Assisted/i);
    expect(buttons()).toEqual(["Preview and activate…"]);
  });

  it("active: pause, run now and turn off", async () => {
    setup([automationStatus({ status: "active", activatedAt: "2030-01-02T10:00:00Z" })]);
    await says(/Active since/);
    expect(buttons()).toEqual(["Pause", "Run now on the library…", "Turn off"]);
  });

  it("paused: resume and turn off", async () => {
    setup([automationStatus({ status: "paused" })]);
    await says(/Paused\. Nothing more is confirmed until you resume.*while paused is not evaluated later/i);
    expect(buttons()).toEqual(["Resume", "Turn off"]);
  });

  it.each([
    ["restored", /database was restored/],
    ["library_changed", /library folder changed/],
    ["mode_changed", /cleanup mode was changed/],
    ["rule_changed", /rule changed/],
  ] as const)("lapsed (%s): says why and asks for the preview again", async (lapsedReason, why) => {
    setup([automationStatus({ status: "lapsed", lapsedReason })]);
    await says(why);
    expect(block()).toHaveTextContent(/activate again/i);
    expect(buttons()).toEqual(["Preview and activate…"]);
  });

  it("unreadable: inactive, and activating records it anew", async () => {
    setup([automationStatus({ status: "unreadable" })]);
    await says(/could not be read, so the rule is inactive/i);
    expect(buttons()).toEqual(["Preview and activate…"]);
  });

  it("unavailable: explains and offers nothing", async () => {
    setup([automationStatus({ status: "unavailable", unavailableReason: "identity_unclear" })]);
    await says(/Unavailable:.*cannot tell reliably/i);
    expect(buttons()).toEqual([]);
  });

  it("focus stays in the section after each action", async () => {
    const { sent, qc, invalidate } = setup([
      automationStatus({ status: "active" }),
      automationStatus({ status: "paused" }),
      automationStatus({ status: "active" }),
    ]);
    const refresh = () => act(() => qc.refetchQueries({ queryKey: ["automation"] }));
    for (const [name, words] of [
      ["Pause", /Paused\./],
      ["Resume", /Active/],
    ] as const) {
      const button = await within(block()).findByRole("button", { name });
      button.focus();
      fireEvent.click(button);
      await waitFor(() => expect(sent.filter((s) => s.method === "POST").length).toBeGreaterThan(0));
      await refresh();
      await says(words);
      await waitFor(() => expect(block().contains(document.activeElement)).toBe(true));
    }
    expect(invalidate).not.toHaveBeenCalled();
  });

  it("offers the list already being worked on", async () => {
    setup([automationStatus({ status: "active" })], {
      "/api/automation/runs": { runs: [run({ kind: "run_now", state: "awaiting_approval", scope: "library" })] },
    });
    await waitFor(() => expect(buttons()).toContain("Show the list…"));
  });
});
