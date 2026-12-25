/** Copy instructions says what happened, and shows the text when it cannot copy (spec 017). */
import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";

import CopyInstructions from "@/components/CopyInstructions";
import { PROCESS_PENDING_INSTRUCTIONS } from "@/lib/agentCopy";

const clipboard = (value: unknown) => Object.defineProperty(navigator, "clipboard", { configurable: true, value });
const press = () => fireEvent.click(screen.getByRole("button", { name: "Copy instructions" }));
const field = () => screen.queryByRole("textbox", { name: "Instructions for your assistant" }) as HTMLTextAreaElement | null;

afterEach(() => clipboard(undefined));

describe("copying the instructions", () => {
  it("puts them on the clipboard and says so", async () => {
    const writeText = vi.fn(async () => {});
    clipboard({ writeText });
    render(<CopyInstructions />);
    press();
    expect(await screen.findByRole("status")).toHaveTextContent("Instructions copied.");
    expect(writeText).toHaveBeenCalledWith(PROCESS_PENDING_INSTRUCTIONS);
    expect(field()).toBeNull();
  });

  it.each([
    ["is absent", undefined],
    ["refuses", { writeText: () => Promise.reject(new Error("denied")) }],
  ])("says so when the clipboard %s, and shows the text selected", async (_why, value) => {
    clipboard(value);
    render(<CopyInstructions />);
    press();
    expect(await screen.findByRole("status")).toHaveTextContent("Couldn't copy. Select the text below and copy it.");
    const shown = field()!;
    expect(shown.readOnly).toBe(true);
    expect(shown.value).toBe(PROCESS_PENDING_INSTRUCTIONS);
    expect([shown.selectionStart, shown.selectionEnd]).toEqual([0, shown.value.length]);
  });

  it("asks to process what is pending and keep listening", () => {
    expect(PROCESS_PENDING_INSTRUCTIONS.startsWith("Process pending Musaic work using the musaic-work-delegation skill")).toBe(true);
    expect(PROCESS_PENDING_INSTRUCTIONS).toMatch(/keep listening/);
    // Cursor first, then the list (the skill's order).
    expect(PROCESS_PENDING_INSTRUCTIONS.indexOf("cursor")).toBeGreaterThan(0);
    expect(PROCESS_PENDING_INSTRUCTIONS.indexOf("cursor")).toBeLessThan(PROCESS_PENDING_INSTRUCTIONS.indexOf("musaic_work_list"));
  });
});
