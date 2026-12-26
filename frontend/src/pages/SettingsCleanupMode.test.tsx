/** Research after scans in Settings (spec 019): knowingly on, plainly off. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

import CleanupModePanel from "@/pages/SettingsCleanupMode";
import { afterScanStatus } from "@/test/researchAfterScan";
import type { AfterScanStatus } from "@/lib/types";

vi.mock("sonner", () => ({ toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() }) }));

afterEach(() => vi.unstubAllGlobals());

interface Opts {
  status: AfterScanStatus[];
  /** What enabling answers. */
  enable?: () => Response;
  batches?: unknown[];
}

function setup({ status, enable, batches = [] }: Opts) {
  const statuses = [...status];
  const sent: { method: string; url: string; body: unknown }[] = [];
  const next = () => (statuses.length > 1 ? statuses.shift()! : statuses[0]!);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      sent.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : null });
      if (url === "/api/research/batches") return Response.json(batches);
      if (url === "/api/research/after-scan") return Response.json(next());
      if (url === "/api/research/after-scan/enable") {
        return enable ? enable() : Response.json(afterScanStatus({ state: "on", consentedAt: "2030-01-01T10:00:00Z" }));
      }
      if (url === "/api/research/after-scan/disable") return Response.json(afterScanStatus());
      if (url === "/api/research/after-scan/cancel-waiting") return Response.json({ cancelled: 2 });
      return Response.json({ cleanup_mode: "assisted" });
    }),
  );
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const invalidate = vi.spyOn(qc, "invalidateQueries");
  qc.setQueryData(["settings"], { cleanup_mode: "assisted" });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <CleanupModePanel />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return { sent, qc, invalidate };
}

const block = () => screen.getByRole("region", { name: "Research after scans" });
const posts = (sent: { method: string; url: string }[]) => sent.filter((s) => s.method === "POST").map((s) => s.url);
const open = async (name = "Turn on…") => {
  fireEvent.click(await within(block()).findByRole("button", { name }));
  return screen.findByRole("dialog");
};
/** As an event would: the status is read again. */
const refresh = (qc: QueryClient) => act(() => qc.refetchQueries({ queryKey: ["research-after-scan"] }));

describe("research after scans in Settings", () => {
  it("says an assistant must be connected first, with nothing to switch", async () => {
    setup({ status: [afterScanStatus({ canEnable: false, assistants: [] })] });
    await within(block()).findByText(/connect an assistant.*first/i);
    expect(within(block()).queryByRole("button")).toBeNull();
    expect(within(block()).queryByRole("switch")).toBeNull();
  });

  it("confirms what will happen before turning on", async () => {
    const { sent, invalidate } = setup({ status: [afterScanStatus()] });
    const dialog = await open();
    for (const words of [
      /after each scan.*looks? (the )?new albums up in MusicBrainz and AcoustID.*without/i,
      /album title, artist, track titles and file names/i,
      /No folder location/i,
      /Helper/,
      /wait until an assistant picks (them|it) up/i,
      /Turn it off/i,
    ]) {
      expect(dialog).toHaveTextContent(words);
    }
    expect(dialog).not.toHaveTextContent(/has not been scanned/i);
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(posts(sent)).toEqual([]);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    const again = await open();
    fireEvent.click(within(again).getByRole("button", { name: "Turn on" }));
    await waitFor(() => expect(posts(sent)).toEqual(["/api/research/after-scan/enable"]));
    expect(sent.find((s) => s.method === "POST")!.body).toEqual({ assistantsFingerprint: "f1" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(invalidate).not.toHaveBeenCalled();
  });

  it("says that a first scan may send every album", async () => {
    setup({ status: [afterScanStatus({ neverScanned: true })] });
    expect(await open()).toHaveTextContent(/has not been scanned yet.*every album/i);
  });

  it("shows the new list and asks again when the assistants changed", async () => {
    const changed = afterScanStatus({
      assistants: [{ id: "p1", name: "Helper" }, { id: "p2", name: "Other" }],
      assistantsFingerprint: "f2",
    });
    let first = true;
    const { sent } = setup({
      status: [afterScanStatus(), changed],
      enable: () => {
        if (!first) return Response.json(afterScanStatus({ state: "on" }));
        first = false;
        return new Response(JSON.stringify({ detail: "The assistants changed", reason: "assistants_changed" }), {
          status: 409,
          headers: { "content-type": "application/json" },
        });
      },
    });
    const dialog = await open();
    fireEvent.click(within(dialog).getByRole("button", { name: "Turn on" }));
    await within(dialog).findByRole("alert");
    await within(dialog).findByText(/Other/);
    fireEvent.click(within(dialog).getByRole("button", { name: "Turn on" }));
    await waitFor(() => expect(sent.filter((s) => s.method === "POST").at(-1)!.body).toEqual({ assistantsFingerprint: "f2" }));
  });

  it("does not blame the assistants for another refusal", async () => {
    setup({
      status: [afterScanStatus()],
      enable: () =>
        new Response(JSON.stringify({ detail: "A restore is running" }), {
          status: 409,
          headers: { "content-type": "application/json" },
        }),
    });
    const dialog = await open();
    fireEvent.click(within(dialog).getByRole("button", { name: "Turn on" }));
    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent("It was not turned on: A restore is running");
  });

  it("asks for a library folder when only that is lacking", async () => {
    setup({ status: [afterScanStatus({ canEnable: false })] });
    await within(block()).findByText(/choose a library folder first/i);
    expect(within(block()).queryByRole("button")).toBeNull();
  });

  it("turns off at once and points to cancelling what waits", async () => {
    const on = afterScanStatus({ state: "on", consentedAt: "2030-01-01T10:00:00Z" });
    const { sent, qc } = setup({
      status: [on, afterScanStatus()],
      batches: [{ batchId: "after1", origin: "after_scan", counts: { queued: 2 }, size: 2 }],
    });
    fireEvent.click(await within(block()).findByRole("button", { name: "Turn off" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => expect(posts(sent)).toEqual(["/api/research/after-scan/disable"]));
    await refresh(qc);
    await within(block()).findByText(/2 requests sent after scans are still waiting/i);
    fireEvent.click(within(block()).getByRole("button", { name: "Cancel waiting requests" }));
    await waitFor(() => expect(posts(sent).at(-1)).toBe("/api/research/after-scan/cancel-waiting"));
    expect(sent.at(-1)!.body).toEqual({});
  });

  it("says why it paused and offers to agree again or turn off", async () => {
    for (const [pausedReason, words] of [
      ["assistants_changed", /assistants.*changed/i],
      ["restored", /database was restored/i],
      ["library_changed", /library folder changed/i],
    ] as const) {
      setup({ status: [afterScanStatus({ state: "paused", pausedReason })] });
      await within(block()).findByText(words);
      expect(within(block()).getByRole("button", { name: "Agree again…" })).toBeVisible();
      expect(within(block()).getByRole("button", { name: "Turn off" })).toBeVisible();
      cleanup();
    }
  });

  it("says when the recorded choice cannot be read", async () => {
    setup({ status: [afterScanStatus({ unreadable: true })] });
    await within(block()).findByText(/could not be read/i);
  });

  it("keeps the focus when the button it was on goes away", async () => {
    const on = afterScanStatus({ state: "on", consentedAt: "2030-01-01T10:00:00Z" });
    const { sent, qc } = setup({ status: [afterScanStatus(), on] });
    const button = await within(block()).findByRole("button", { name: "Turn on…" });
    button.focus();
    fireEvent.click(button);
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Turn on" }));
    await waitFor(() => expect(posts(sent)).toHaveLength(1));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    // The event's refresh comes after the dialog has given the focus back.
    await act(() => new Promise<void>((done) => setTimeout(done, 20)));
    await refresh(qc);
    await within(block()).findByRole("button", { name: "Turn off" });
    await waitFor(() => expect(document.activeElement).toHaveTextContent(/^On, since/));
  });

  it("leaves the mode alone", async () => {
    const { sent } = setup({ status: [afterScanStatus()] });
    const dialog = await open();
    fireEvent.click(within(dialog).getByRole("button", { name: "Turn on" }));
    await waitFor(() => expect(posts(sent)).toHaveLength(1));
    expect(screen.getByRole("radio", { name: "Assisted", hidden: true })).toBeChecked();
    expect(sent.filter((s) => s.method === "PUT")).toEqual([]);
  });
});
