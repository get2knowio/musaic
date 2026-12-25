import { describe, expect, it } from "vitest";

import { waitingWords, workWords, type WorkFacts } from "@/lib/workWords";

const now = Date.now();
const ago = (s: number) => new Date(now - s * 1000).toISOString();
const held = {
  holder: "Claude",
  attempts: 2,
  maxAttempts: 3,
  claimedAt: ago(300),
  lastHeartbeatAt: ago(5),
  leaseExpiresAt: new Date(now + 240_000).toISOString(),
};

const CASES: [string, WorkFacts][] = [
  ["waiting", { state: "queued", waitingForAgent: true }],
  ["listening", { state: "queued", waitingForAgent: false }],
  ["claimed", { state: "claimed", ...held }],
  ["running", { state: "running", ...held }],
  ["proposal", { state: "awaiting_review", outcome: "proposal" }],
  ["no match", { state: "awaiting_review", outcome: "no_match" }],
  ["needs input", { state: "awaiting_review", outcome: "needs_input" }],
  ["returned", { state: "awaiting_review", outcome: null }],
  ["applied", { state: "applied" }],
  ["discarded", { state: "discarded" }],
  ["failed", { state: "failed", endReason: "failed" }],
  ["cancelled", { state: "cancelled", endReason: "cancelled" }],
  ["stale", { state: "cancelled", endReason: "stale_context" }],
];

const text = (item: WorkFacts, names: string[] | null = ["Claude"]) => {
  const w = workWords(item, names);
  return [w.words, ...w.detail, w.next ?? ""].join(" | ");
};

describe("the words for a request's state", () => {
  it("tells every state apart by its words alone", () => {
    const words = CASES.map(([, item]) => workWords(item, ["Claude"]).words);
    expect(new Set(words).size).toBe(CASES.length);
    expect(words.every((w) => w.length > 0)).toBe(true);
  });

  it.each([
    ["queued", true],
    ["queued", false],
  ])("never says a %s request is in progress or names a holder", (state, waitingForAgent) => {
    // A holder on a queued item would be stale data: it is not repeated.
    const said = text({ ...held, state, waitingForAgent, attempts: 1 });
    expect(said).not.toMatch(/in progress|running|held by/i);
    expect(said).not.toContain("Claimed by");
  });

  it("names whom to ask when exactly one assistant may take the work", () => {
    expect(waitingWords(["Claude"])).toBe("Waiting for you to ask Claude to start");
    expect(waitingWords(["Claude", "Other"])).toBe("Waiting for you to ask an assistant to start");
    expect(waitingWords(null)).toBe("Waiting for you to ask an assistant to start");
    expect(waitingWords([])).toBe("Waiting: no assistant may take this work");
    expect(text({ state: "queued", waitingForAgent: true }, [])).toContain("Connect an assistant");
    expect(text({ state: "queued", waitingForAgent: true })).toContain("Copy the instructions");
  });

  it("shows only what Musaic knows as progress", () => {
    const said = text({ state: "running", ...held });
    expect(said).toContain("Held by Claude");
    expect(said).toContain("attempt 2 of 3");
    expect(said).toContain("claimed 5 minutes ago");
    expect(said).toContain("last renewed just now");
    expect(said).toContain("runs out at");
    expect(said).not.toContain("%");
  });

  it.each([
    ["lease_expired", "The earlier claim ran out."],
    ["released", "The assistant gave it back."],
    ["revoked", "The assistant that held it was removed."],
    ["failed", "The last attempt failed."],
  ] as const)("says why a request is queued again after %s, with the attempt to come", (endReason, why) => {
    const said = text({ state: "queued", waitingForAgent: true, endReason, attempts: 1, maxAttempts: 3 });
    expect(said).toContain(why);
    expect(said).toContain("Next is attempt 2 of 3.");
  });

  it.each([
    ["lease_expired", "The claim ran out and no attempts are left."],
    ["released", "The assistant gave it back and no attempts are left."],
    ["revoked", "The assistant was removed and no attempts are left."],
    ["failed", "The assistant could not do it."],
    ["apply_failed", "Applying the changes did not finish."],
  ] as const)("says why a request failed (%s) and what comes next", (endReason, why) => {
    const w = workWords({ state: "failed", endReason }, null);
    expect(w.detail).toContain(why);
    expect(w.next).toBeTruthy();
  });

  it("gives the assistant's own words as the assistant's", () => {
    expect(text({ state: "failed", endReason: "failed", lastError: "BUSY: nothing to read" })).toContain(
      "The assistant said: BUSY: nothing to read",
    );
    expect(text({ state: "failed", endReason: "apply_failed", lastError: "The files changed." })).not.toContain(
      "assistant said",
    );
  });

  it("says a changed album in words, with Ask again", () => {
    const w = workWords({ state: "cancelled", endReason: "stale_context", lastError: "stale_context" }, null);
    expect(w.words).toBe("The album changed after this was asked");
    expect(w.next).toBe("Ask again");
  });

  it("offers the next step for each answer", () => {
    const next = (outcome: "proposal" | "no_match" | "needs_input") =>
      workWords({ state: "awaiting_review", outcome }, null).next;
    expect(next("proposal")).toBe("Review the suggestion");
    expect(next("no_match")).toBe("Compare editions by hand");
    expect(next("needs_input")).toBe("See the question");
  });
});
