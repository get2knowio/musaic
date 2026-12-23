/**
 * The Rescan command goes one way whichever page is open (spec 009, FR-048).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { triggerRescan } from "@/lib/rescanController";
import { resetScanSession } from "@/lib/scanSession";
import { attachScanOwner, getScanActivity, resetScanActivity } from "@/lib/scanActivity";
import { installScanServer, openedStreams, rescans, type ScanServer } from "@/test/scanServer";

let server: ScanServer;
beforeEach(() => {
  resetScanSession();
  resetScanActivity();
  server = installScanServer();
});
afterEach(() => vi.unstubAllGlobals());

describe("triggerRescan", () => {
  for (const where of ["the Library", "Review"]) {
    it(`from ${where}: one rescan, no scan stream, nothing on a second activation`, async () => {
      // The Library reads the scan's events while it is open.
      const detach = where === "the Library" ? attachScanOwner() : () => {};
      await triggerRescan();
      await triggerRescan();
      expect(rescans(server)).toHaveLength(1);
      expect(openedStreams()).toHaveLength(0);
      expect(getScanActivity().phase).toBe("starting");
      detach();
    });
  }

  it("fails with the server's reason", async () => {
    server.refusal = "A restore is running";
    await expect(triggerRescan()).rejects.toThrow("A restore is running");
  });
});
