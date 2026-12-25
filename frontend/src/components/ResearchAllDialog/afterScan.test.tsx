/** The offer of research after scans in the preview (spec 019). */
import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";

import { afterScanStatus } from "@/test/researchAfterScan";
import { preview, renderDialog, sendButton } from "./harness";

afterEach(() => vi.unstubAllGlobals());

const offer = () => screen.queryByRole("button", { name: "Also send new albums after each scan…" });
const ready = () => screen.findByRole("checkbox", { name: /Ask about/ });

describe("the offer in the preview", () => {
  it("is shown only when it can be turned on and is not on", async () => {
    for (const [status, shown] of [
      [afterScanStatus(), true],
      [afterScanStatus({ state: "paused", pausedReason: "restored" }), true],
      [afterScanStatus({ state: "on" }), false],
      [afterScanStatus({ canEnable: false }), false],
    ] as const) {
      const view = renderDialog({ previews: [preview()], afterScan: status });
      await ready();
      await waitFor(() => expect(view.sent.some((s) => s.url === "/api/research/after-scan")).toBe(true));
      if (shown) await waitFor(() => expect(offer()).not.toBeNull());
      else expect(offer()).toBeNull();
      view.unmount();
    }
  });

  it("opens the same confirmation and neither confirms the run nor is ticked by it", async () => {
    const view = renderDialog({ previews: [preview()], afterScan: afterScanStatus() });
    await ready();
    fireEvent.click(await screen.findByRole("button", { name: "Also send new albums after each scan…" }));
    const confirm = await screen.findByRole("dialog", { name: /after each scan/i });
    expect(confirm).toHaveTextContent(/MusicBrainz and AcoustID/);
    fireEvent.click(within(confirm).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: /after each scan/i })).toBeNull());
    expect(view.confirmations()).toEqual([]);
    expect(sendButton()).toBeEnabled();
    fireEvent.click(sendButton());
    await waitFor(() => expect(view.confirmations()).toHaveLength(1));
    expect(view.sent.filter((s) => s.url === "/api/research/after-scan/enable")).toEqual([]);
  });
});
