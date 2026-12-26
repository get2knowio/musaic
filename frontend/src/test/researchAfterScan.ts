/** Invented answers of the research-after-scan routes (spec 019). */
import type { AfterScanStatus, ScanResearch } from "@/lib/types";

export const afterScanStatus = (over: Partial<AfterScanStatus> = {}): AfterScanStatus => ({
  state: "off",
  assistants: [{ id: "p1", name: "Helper" }],
  assistantsFingerprint: "f1",
  canEnable: true,
  neverScanned: false,
  unreadable: false,
  ...over,
});

export const research = (over: Partial<ScanResearch> = {}): ScanResearch => ({
  state: "done",
  queued: 2,
  leftOut: { alreadyAsked: 0, awaitingApproval: 0, settled: 0, missing: 0, held: 0, notAskable: 0 },
  batchId: "after1",
  ...over,
});
