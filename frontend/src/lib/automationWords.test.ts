import { describe, expect, it } from "vitest";

import { countsSentence, outcomeText, scanAutomationSentence, waitingText } from "@/lib/automationWords";
import { counts, scanAutomation } from "@/test/automation";

describe("the automation rule's words", () => {
  it.each([
    [counts(), "No albums."],
    [counts({ confirmed: 1 }), "1 album: 1 confirmed, 0 not confirmed."],
    [counts({ confirmed: 2, notUnique: 3, changed: 1 }), "6 albums: 2 confirmed, 4 not confirmed."],
    [counts({ confirmed: 1, pending: 2 }), "3 albums: 1 confirmed, 0 not confirmed, 2 still to look at."],
  ])("counts %#", (c, words) => expect(countsSentence(c)).toBe(words));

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
    expect(outcomeText("changed", "another_release")).toBe("Not confirmed: another release fits now.");
    expect(outcomeText("could_not_evaluate", "lookup_failed")).toBe(
      "Could not be evaluated: the catalog lookup kept failing.",
    );
    expect(outcomeText(null)).toBe("Not evaluated yet.");
    expect(outcomeText("excluded", "something_new")).toBe("Not evaluated: something_new.");
  });
});
