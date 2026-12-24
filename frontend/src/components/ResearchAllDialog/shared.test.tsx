/** What is shared, who may take the work, and the hint. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";

import { resetResearchRuns } from "@/lib/researchRuns";
import { assistant, dialog, preview, renderDialog, sendButton } from "./harness";

afterEach(() => {
  resetResearchRuns();
  vi.unstubAllGlobals();
});

const hint = () => screen.getByRole("textbox", { name: /hint/i });

describe("what is shared and with whom", () => {
  it("names the shared fields and says that no folder location is one", async () => {
    renderDialog();
    await screen.findByRole("heading", { name: "What is shared" });
    expect(dialog()).toHaveTextContent("album title, artist, track titles, file names and your hint");
    expect(dialog()).toHaveTextContent("No folder location is shared.");
  });

  it("lists each assistant with its permissions and what any of them may do", async () => {
    renderDialog({ previews: [preview({ assistants: [assistant("Helper"), assistant("Reader", false)] })] });
    const list = await screen.findByRole("list", { name: "Assistants" });
    const [helper, reader] = within(list).getAllByRole("listitem");
    expect(helper).toHaveTextContent("Helper");
    expect(helper).toHaveTextContent("Read your library: Allow");
    expect(helper).toHaveTextContent("Suggest fixes for you to review: Allow");
    expect(helper).toHaveTextContent("May take this work");
    expect(reader).toHaveTextContent("Cannot take this work");
    expect(dialog()).toHaveTextContent("Any assistant that may take work can claim any of it");
    expect(dialog()).toHaveTextContent("may consult outside services");
    expect(dialog()).toHaveTextContent("none found");
  });

  it("cannot be confirmed with no assistant, and points to Settings and, for one album, the comparison", async () => {
    const view = renderDialog({
      scope: { kind: "album", album_id: "a" },
      previews: [preview({ assistants: [], confirmable: false, not_confirmable_reason: "no_assistant" })],
    });
    expect(await screen.findByText("No assistant can take work.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Add an assistant in Settings" })).toHaveAttribute("href", "/settings#agents");
    expect(sendButton()).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Compare editions" }));
    expect(view.onCompare).toHaveBeenCalledWith("a");
  });

  it("offers no comparison for several albums", async () => {
    renderDialog({ previews: [preview({ assistants: [], confirmable: false, not_confirmable_reason: "no_assistant" })] });
    await screen.findByText("No assistant can take work.");
    expect(screen.queryByRole("button", { name: "Compare editions" })).toBeNull();
  });

  it("sends nothing on Enter, on leaving the hint or while composing", async () => {
    const view = renderDialog();
    await screen.findByText("1 album, 1 request");
    fireEvent.change(hint(), { target: { value: "the Japanese pressing" } });
    fireEvent.keyDown(hint(), { key: "Enter" });
    fireEvent.keyDown(hint(), { key: "Enter", isComposing: true });
    fireEvent.keyUp(hint(), { key: "Enter" });
    fireEvent.blur(hint());
    expect(hint().closest("form")).toBeNull();
    expect(view.confirmations()).toEqual([]);
    fireEvent.click(sendButton());
    await waitFor(() => expect(view.confirmations()).toHaveLength(1));
    expect(view.confirmations()[0]!.body.hint).toBe("the Japanese pressing");
  });

  it("refuses a hint over the limit, counted in characters, and shortens nothing", async () => {
    renderDialog();
    await screen.findByText("1 album, 1 request");
    // Two UTF-16 units each: a thousand of them are still allowed.
    fireEvent.change(hint(), { target: { value: "𝄞".repeat(1000) } });
    expect(sendButton()).toBeEnabled();
    expect(dialog()).toHaveTextContent("1000 of 1000 characters");
    fireEvent.change(hint(), { target: { value: "𝄞".repeat(1001) } });
    expect(sendButton()).toBeDisabled();
    expect(hint()).toHaveAttribute("aria-invalid", "true");
    expect(dialog()).toHaveTextContent("Use a hint of at most 1000 characters.");
    expect([...(hint() as HTMLTextAreaElement).value]).toHaveLength(1001);
    expect(hint()).not.toHaveAttribute("maxlength");
  });
});
