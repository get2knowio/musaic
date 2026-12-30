import { describe, expect, it } from "vitest";
import { scanResearchSentence, scanResearchText } from "@/lib/afterScanWords";
import type { ScanResearch } from "@/lib/types";

const owed = (waitingReason?: string) => ({ state: "owed", waitingReason, queued: 0 }) as ScanResearch;
const skipped = (reason: string, queued = 0) => ({ state: "skipped", reason, queued }) as ScanResearch;

describe("what a scan's research waits for", () => {
  it.each([
    ["checks_running", "Not sent to research yet: some checks have not finished."],
    ["checks_incomplete", "Not sent to research yet: some checks could not finish."],
    ["looking_up", "Not sent to research yet: looking the new albums up first."],
    [undefined, "Not sent to research yet."],
  ])("says so for %s", (reason, words) => {
    expect(scanResearchText(owed(reason))).toBe(words);
  });

  it("leaves out a reason it does not know", () => {
    for (const unknown of ["the_moon", "toString"]) {
      expect(scanResearchText(owed(unknown))).toBe("Not sent to research yet.");
      expect(scanResearchSentence(owed(unknown))).toBe("The new albums are waiting to be sent to research.");
      expect(scanResearchText(skipped(unknown))).toBe("Nothing sent to research.");
      expect(scanResearchText(skipped(unknown, 2))).toBe("2 sent to research after this scan.");
    }
    expect(scanResearchText(skipped("off"))).toBe("Nothing sent to research: research after scans was off.");
  });
});
