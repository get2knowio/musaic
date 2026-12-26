import { describe, expect, it } from "vitest";

import { countsSentence, outcomeText, scanAutomationSentence, waitingText } from "@/lib/automationWords";
import { counts, scanAutomation } from "@/test/automation";

describe("the automation rule's words", () => {
  it.each([
    ["done", counts(), "No albums."],
    ["done", counts({ confirmed: 1 }), "1 album: 1 confirmed, 0 not confirmed."],
    ["done", counts({ confirmed: 2, notUnique: 3, changed: 1 }), "6 albums: 2 confirmed, 4 not confirmed."],
    ["running", counts({ confirmed: 1, pending: 2 }), "3 albums: 1 confirmed, 0 not confirmed, 2 still to look at."],
    ["running", counts({ confirmed: 1, wouldConfirm: 2 }), "3 albums: 2 to confirm, 1 confirmed, 0 not confirmed."],
    // A run that is over looks at nothing more.
    ["skipped", counts({ confirmed: 1, pending: 2 }), "3 albums: 1 confirmed, 0 not confirmed, 2 not looked at."],
    ["cancelled", counts({ wouldConfirm: 2 }), "2 albums: 0 confirmed, 0 not confirmed, 2 fitted but left as they were."],
  ] as const)("counts %#", (state, c, words) => expect(countsSentence({ state, counts: c })).toBe(words));

  it.each([
    [0, 0, "The automation rule had no album to look at."],
    [1, 0, "The automation rule confirmed 1 album and left 0 unconfirmed."],
    [2, 5, "The automation rule confirmed 2 albums and left 5 unconfirmed."],
  ])("one sentence for a finished run (%i, %i)", (confirmed, notConfirmed, words) => {
    expect(scanAutomationSentence(scanAutomation({ confirmed, notConfirmed }))).toBe(words);
  });

  it("says a waiting run is waiting, and why, never that it is done", () => {
    for (const waiting of ["paused", "unreadable", "no_library", "scan", "restore", "checks", "offline"] as const) {
      const words = scanAutomationSentence(scanAutomation({ state: "owed", confirmed: 0, notConfirmed: 0, waiting }))!;
      expect(words).toContain(waitingText(waiting));
      expect(words).not.toMatch(/finished|confirmed 0|done/i);
    }
    expect(scanAutomationSentence(scanAutomation({ state: "running", waiting: "paused" }))).toMatch(
      /1 album confirmed so far.*paused/,
    );
  });

  it("says a skipped run and why", () => {
    expect(scanAutomationSentence(scanAutomation({ state: "skipped", reason: "paused", confirmed: 0, notConfirmed: 0 }))).toBe(
      "The automation rule did not look at the new albums: it was paused when the scan finished. Run now can cover them.",
    );
    expect(scanAutomationSentence(scanAutomation({ state: "skipped", reason: "lapsed", confirmed: 1, notConfirmed: 0 }))).toMatch(
      /stopped: the rule was no longer activated.*1 album confirmed/,
    );
    expect(scanAutomationSentence(null)).toBeNull();
  });

  it("words an outcome with its reason, and an unknown one as itself", () => {
    expect(outcomeText("changed", "another_release", "done")).toBe("Not confirmed: another release fits now.");
    expect(outcomeText("could_not_evaluate", "lookup_failed", "done")).toBe(
      "Could not be evaluated: the catalog lookup kept failing.",
    );
    expect(outcomeText(null, undefined, "running")).toBe("Not evaluated yet.");
    expect(outcomeText(null, undefined, "interrupted")).toBe("Not evaluated: the run ended first.");
    expect(outcomeText("would_confirm", undefined, "awaiting_approval")).toBe("Would be confirmed.");
    expect(outcomeText("would_confirm", undefined, "cancelled")).toBe("Not confirmed: the run ended first.");
    expect(outcomeText("excluded", "something_new", "done")).toBe("Not evaluated: something_new.");
  });
});
