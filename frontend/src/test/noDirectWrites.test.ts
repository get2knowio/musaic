/** Spec 014, SC-008: nothing in the app asks for a write that has no preview. */
import { describe, expect, it } from "vitest";

const sources = import.meta.glob(["../**/*.{ts,tsx}", "!../**/*.test.{ts,tsx}", "!../test/**"], {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

/** The withdrawn routes and the client names that drove them. */
const WITHDRAWN = [
  "apply/stream",
  "cover/upload",
  "useApplyStream",
  "applyRegistry",
  "ApplyProgress",
  "correctionsPayload",
];

describe("the withdrawn direct writes", () => {
  it("are read from the sources", () => {
    expect(Object.keys(sources).length).toBeGreaterThan(50);
  });

  it.each(WITHDRAWN)("no source file names %s", (name) => {
    expect(Object.entries(sources).filter(([, text]) => text.includes(name)).map(([file]) => file)).toEqual([]);
  });
});
