/**
 * The fix dialog's two steps: the hint, then a review that says what will
 * happen for that hint. Only the review's action applies or sends.
 */
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";

import HintDialog from "./HintDialog";
import { makeJob } from "@/test/fixtures";

type Props = React.ComponentProps<typeof HintDialog>;

function open(over: Partial<Props> = {}) {
  const onSubmit = vi.fn();
  const onCancel = vi.fn();
  function Harness() {
    const [shown, setShown] = useState(false);
    return (
      <>
        <button type="button" onClick={() => setShown(true)}>
          Opener
        </button>
        <HintDialog
          open={shown}
          purpose="fix"
          mode="metadata"
          albumTitle="So Much In Love"
          checkId="tags-out-of-sync"
          onSubmit={(hint, attach) => {
            onSubmit(hint, attach);
            setShown(false);
          }}
          onCancel={() => {
            onCancel();
            setShown(false);
          }}
          {...over}
        />
      </>
    );
  }
  render(<Harness />);
  const opener = screen.getByRole("button", { name: "Opener" });
  opener.focus();
  fireEvent.click(opener);
  return { opener, onSubmit, onCancel };
}

const dialog = () => screen.getByRole("dialog");
const hintBox = () => screen.getByRole("textbox") as HTMLTextAreaElement;
const type = (value: string) => fireEvent.change(hintBox(), { target: { value } });
const next = () => fireEvent.click(screen.getByRole("button", { name: "Continue" }));
const statement = () => {
  const id = dialog().getAttribute("aria-describedby") ?? "";
  return document.getElementById(id)?.textContent ?? "";
};
const action = (name: string) => screen.getByRole("button", { name });

describe("the title", () => {
  it.each([
    ["tags-out-of-sync", "metadata", "Fill missing tags"],
    ["track-gaps", "metadata", "Fix track numbers"],
    ["no-cover-art", "cover", "Find cover art"],
    ["unidentified-album", "metadata", "Identify album"],
  ] as const)("of a fix names what it does, never a suggestion (%s)", (checkId, mode, name) => {
    open({ checkId, mode });
    expect(screen.getByRole("dialog", { name })).toBeTruthy();
    next();
    expect(screen.getByRole("dialog", { name })).toBeTruthy();
  });

  it("of a research request stays a suggestion", () => {
    open({ purpose: "research", checkId: null });
    expect(screen.getByRole("dialog", { name: "Suggest metadata fixes" })).toBeTruthy();
  });
});

describe("step 1", () => {
  it("has Continue and submits nothing", () => {
    const { onSubmit } = open();
    expect(screen.queryByRole("button", { name: /Apply|Send|Find and apply|save match/ })).toBeNull();
    next();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("the submit shortcut only advances, and the second one does nothing", () => {
    const { onSubmit } = open();
    fireEvent.keyDown(hintBox(), { key: "Enter", ctrlKey: true });
    expect(screen.queryByRole("textbox")).toBeNull();
    fireEvent.keyDown(document.activeElement!, { key: "Enter", metaKey: true });
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("ignores the shortcut while text is being composed or a submission is pending", () => {
    open();
    fireEvent.keyDown(hintBox(), { key: "Enter", ctrlKey: true, isComposing: true });
    fireEvent.keyDown(hintBox(), { key: "Enter", ctrlKey: true, keyCode: 229 });
    expect(screen.getByRole("textbox")).toBeTruthy();
  });

  it("ignores the shortcut while pending", () => {
    open({ pending: true });
    fireEvent.keyDown(hintBox(), { key: "Enter", ctrlKey: true });
    expect(screen.getByRole("textbox")).toBeTruthy();
  });

  it("plain Enter does not leave the step", () => {
    const { onSubmit } = open();
    fireEvent.keyDown(hintBox(), { key: "Enter" });
    expect(screen.getByRole("textbox")).toBeTruthy();
    expect(onSubmit).not.toHaveBeenCalled();
  });
});

describe("step 2", () => {
  it.each<[string, Partial<Props>, string, RegExp[]]>([
    [
      "tags-out-of-sync",
      {},
      "Apply corrections",
      [/corrections are applied to its files now/, /Album, sort and track tags are written/, /sent to your assistant/],
    ],
    [
      "track-gaps",
      { checkId: "track-gaps" },
      "Apply corrections",
      [/applied to its files now/, /Track numbers are written/, /renamed to follow/, /catalog match can be saved/, /sent to your assistant/],
    ],
    [
      "no-cover-art",
      { checkId: "no-cover-art", mode: "cover" },
      "Find and apply cover",
      [/applied to its files now/, /embedded in every track/, /cover file/, /sent to your assistant/],
    ],
    [
      "unidentified-album",
      { checkId: "unidentified-album" },
      "Identify and save match",
      [/No file is changed/, /catalog match is saved/, /sent to your assistant/],
    ],
  ])("says what an empty hint does for %s", (_check, over, label, patterns) => {
    const { onSubmit } = open(over);
    // Whitespace is no hint.
    type("   ");
    next();
    expect(statement()).toContain("So Much In Love");
    for (const p of patterns) expect(statement()).toMatch(p);
    fireEvent.click(action(label));
    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onSubmit).toHaveBeenCalledWith("", false);
  });

  it.each(["tags-out-of-sync", "track-gaps", "no-cover-art", "unidentified-album"])(
    "says that a typed hint only sends a request (%s)",
    (checkId) => {
      const { onSubmit } = open({ checkId, mode: checkId === "no-cover-art" ? "cover" : "metadata" });
      type("2012 reissue ");
      next();
      expect(statement()).toContain("So Much In Love");
      expect(statement()).toMatch(/your hint are sent to your assistant/);
      expect(statement()).toMatch(/No file is changed now/);
      expect(statement()).not.toMatch(/applied to its files/);
      fireEvent.click(action("Send to assistant"));
      expect(onSubmit).toHaveBeenCalledWith("2012 reissue", false);
    },
  );

  it.each(["", "a hint"])("says that the panel's research request changes no file (hint: '%s')", (hint) => {
    open({ purpose: "research", checkId: null });
    type(hint);
    next();
    expect(statement()).toContain("So Much In Love");
    expect(statement()).toMatch(/any hint are sent to your assistant/);
    expect(statement()).toMatch(/No file is changed/);
    expect(action("Send to assistant")).toBeTruthy();
  });

  it("takes focus to the statement, and Back keeps the hint", async () => {
    open();
    type("keep me");
    next();
    expect(document.activeElement).toBe(document.getElementById(dialog().getAttribute("aria-describedby")!));
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(hintBox().value).toBe("keep me");
    await waitFor(() => expect(document.activeElement).toBe(hintBox()));
  });

  it("is not applied by the second click of a double click on Continue", () => {
    const { onSubmit } = open();
    next();
    fireEvent.click(action("Apply corrections"), { detail: 2 });
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("disables the action while pending", () => {
    open({ pending: true });
    next();
    expect((screen.getByRole("button", { name: /Sending|Apply corrections/ }) as HTMLButtonElement).disabled).toBe(true);
  });
});

describe("leaving", () => {
  it.each<[string, boolean, () => void]>([
    ["Cancel on step 1", false, () => fireEvent.click(screen.getByRole("button", { name: "Cancel" }))],
    ["Escape on step 1", false, () => fireEvent.keyDown(dialog(), { key: "Escape" })],
    ["Cancel on step 2", true, () => fireEvent.click(screen.getByRole("button", { name: "Cancel" }))],
    ["Escape on step 2", true, () => fireEvent.keyDown(dialog(), { key: "Escape" })],
  ])("%s cancels only, and returns focus", async (_name, second, leave) => {
    const { opener, onSubmit, onCancel } = open();
    if (second) next();
    leave();
    expect(onCancel).toHaveBeenCalledTimes(1);
    expect(onSubmit).not.toHaveBeenCalled();
    await waitFor(() => expect(document.activeElement).toBe(opener));
  });

  it("still shows prior cover attempts, on both steps", () => {
    open({
      mode: "cover",
      checkId: "no-cover-art",
      priorCoverAttempts: [makeJob({ id: "g", status: "failed", job_type: "cover", error: "no luck" })],
    });
    expect(dialog().textContent).toContain("Previously tried 1 time");
    next();
    expect(dialog().textContent).toContain("Previously tried 1 time");
  });
});
