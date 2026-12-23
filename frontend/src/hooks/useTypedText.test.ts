import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { useTypedText } from "./useTypedText";

function setup(initial = "") {
  const write = vi.fn();
  const hook = renderHook(({ stored }) => useTypedText(stored, write), {
    initialProps: { stored: initial },
  });
  const type = (value: string) => act(() => hook.result.current[1](value));
  const store = (stored: string) => hook.rerender({ stored });
  return { hook, write, type, store, text: () => hook.result.current[0] };
}

describe("useTypedText", () => {
  it("shows what was typed at once and writes it", () => {
    const t = setup();
    t.type("a");
    expect(t.text()).toBe("a");
    expect(t.write).toHaveBeenLastCalledWith("a");
  });

  it("keeps later keys when an earlier value comes back late", () => {
    const t = setup();
    t.type("a");
    t.type("ab");
    t.type("abc");
    t.store("a");
    expect(t.text()).toBe("abc");
    t.store("ab");
    expect(t.text()).toBe("abc");
    t.store("abc");
    expect(t.text()).toBe("abc");
  });

  it("keeps the text when a stored value is skipped", () => {
    const t = setup();
    t.type("a");
    t.type("ab");
    t.store("ab");
    expect(t.text()).toBe("ab");
  });

  it("takes a value it did not write", () => {
    const t = setup("abc");
    t.store("");
    expect(t.text()).toBe("");
    t.type("x");
    t.store("x");
    t.store("elsewhere");
    expect(t.text()).toBe("elsewhere");
  });

  it("takes a value written by something else while its own are on their way", () => {
    const t = setup();
    t.type("a");
    t.store("other");
    expect(t.text()).toBe("other");
    // The late "a" is no longer one of ours.
    t.store("a");
    expect(t.text()).toBe("a");
  });
});
