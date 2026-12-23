/** A source that failed is never "empty" or "loading for ever". */
import { describe, expect, it } from "vitest";

import { sourceStateOf } from "@/lib/sourceState";

describe("sourceStateOf", () => {
  it.each<[string, Parameters<typeof sourceStateOf>[0], string]>([
    ["answered", { status: "success", data: [] }, "ok"],
    ["failed with nothing kept", { status: "error", data: undefined }, "unavailable"],
    ["failed with a last answer", { status: "error", data: [] }, "stale"],
    ["not answered yet", { status: "pending", data: undefined }, "loading"],
    ["asked again after failing", { status: "pending", data: undefined, isFetched: true }, "unavailable"],
  ])("%s", (_name, q, state) => expect(sourceStateOf(q)).toBe(state));
});
