/** The one confirmation: progress, result, refusals, drops and what is said. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";

import { resetResearchRuns } from "@/lib/researchRuns";
import {
  announced,
  dialog,
  finished,
  preview,
  refusal,
  renderDialog,
  result,
  row,
  sendButton,
  stream,
} from "./harness";

afterEach(() => {
  resetResearchRuns();
  vi.unstubAllGlobals();
});

const ready = () => screen.findByText("1 album, 1 request");
const tick = () => act(() => new Promise<void>((r) => setTimeout(r, 10)));

describe("confirming", () => {
  it("sends one confirmation, however often it is pressed", async () => {
    const s = stream();
    const view = renderDialog({ confirms: [s.response] });
    await ready();
    const send = sendButton();
    fireEvent.click(send);
    fireEvent.click(send);
    await tick();
    expect(view.confirmations()).toHaveLength(1);
  });

  it("shows progress with Stop, and what stopping leaves", async () => {
    const s = stream();
    const view = renderDialog({ confirms: [s.response] });
    await ready();
    fireEvent.click(sendButton());
    await tick();
    act(() => {
      s.send("start", { batch_id: "b", total: 14 });
      s.send("progress", { done: 3, total: 14 });
    });
    expect(await screen.findByText("Asked 3 of 14")).toBeInTheDocument();
    expect(screen.getByRole("progressbar")).toHaveAttribute("value", "3");
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    expect(await screen.findByText(/Stopped after at least 3 of 14/)).toBeInTheDocument();
    expect(dialog()).toHaveTextContent("What was queued stays");
    expect(announced()).toBe("Stopped. What was queued stays.");
    expect(view.confirmations()).toHaveLength(1);
  });

  it("shows the five totals and the albums blocked and failed, with why", async () => {
    const done = result({
      queued: 4,
      already_requested: 1,
      settled: 2,
      blocked: 2,
      failed: 1,
      blocked_albums: [
        { album_id: "a", reason: "missing" },
        { album_id: "zz", reason: "assistants_changed" },
      ],
      failed_albums: [{ album_id: "b", reason: "The folder could not be read." }],
    });
    renderDialog({ confirms: [finished(done)] });
    await ready();
    fireEvent.click(sendButton());
    const totals = await screen.findByRole("list", { name: "Result" });
    expect(within(totals).getAllByRole("listitem").map((li) => li.textContent)).toEqual([
      "4 queued",
      "1 already requested",
      "2 settled meanwhile",
      "2 blocked",
      "1 failed",
    ]);
    const blocked = screen.getByRole("list", { name: "Blocked" });
    expect(blocked).toHaveTextContent("Title a: the folder is missing");
    expect(blocked).toHaveTextContent("zz: the assistants that may take work changed");
    expect(screen.getByRole("list", { name: "Failed" })).toHaveTextContent("Title b: The folder could not be read.");
    expect(announced()).toBe("Finished. 4 queued.");
  });

  it("says nothing was sent after a refusal, shows the present preview and asks again", async () => {
    const view = renderDialog({
      previews: [preview(), preview({ preview_id: "two", rows: [row("a", "identification"), row("b", "identification")] })],
      confirms: [refusal(409, "The assistants that may take work changed."), finished()],
    });
    await ready();
    fireEvent.click(sendButton());
    expect(await screen.findByText(/Nothing was sent/, { ignore: "[data-research-status]" })).toBeInTheDocument();
    expect(dialog()).toHaveTextContent("The assistants that may take work changed.");
    expect(await screen.findByText("2 albums, 2 requests")).toBeInTheDocument();
    expect(announced()).toContain("Nothing was sent.");
    fireEvent.click(sendButton());
    await waitFor(() => expect(view.confirmations()).toHaveLength(2));
    expect(view.confirmations()[1]!.body.preview_id).toBe("two");
  });

  it("offers to continue after a dropped connection, with the same preview", async () => {
    const s = stream();
    const view = renderDialog({ confirms: [s.response, finished(result({ queued: 11, already_requested: 3 }))] });
    await ready();
    fireEvent.click(sendButton());
    await tick();
    act(() => {
      s.send("start", { batch_id: "b", total: 14 });
      s.send("progress", { done: 3, total: 14 });
    });
    await screen.findByText("Asked 3 of 14");
    act(() => s.drop());
    expect(await screen.findByText(/The connection was lost after at least 3 of 14/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    expect(await screen.findByText("3 already requested")).toBeInTheDocument();
    expect(view.confirmations()[1]!.body).toEqual(view.confirmations()[0]!.body);
  });

  it("does not claim nothing was sent when continuing is refused after some was", async () => {
    const s = stream();
    renderDialog({ confirms: [s.response, refusal(410, "That preview is no longer held.")] });
    await ready();
    fireEvent.click(sendButton());
    await tick();
    act(() => {
      s.send("start", { batch_id: "b", total: 14 });
      s.send("progress", { done: 3, total: 14 });
    });
    await screen.findByText("Asked 3 of 14");
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    fireEvent.click(await screen.findByRole("button", { name: "Continue" }));
    const said = await screen.findByText(/no longer held/, { ignore: "[data-research-status]" });
    expect(said).toHaveTextContent("Nothing more was sent. What was queued before stays.");
    expect(said).not.toHaveTextContent("Nothing was sent");
  });

  it("leaves a run going when closed, and says so", async () => {
    const s = stream();
    const view = renderDialog({ confirms: [s.response] });
    await ready();
    fireEvent.click(sendButton());
    await tick();
    act(() => s.send("start", { batch_id: "b", total: 2 }));
    await screen.findByText("Asked 0 of 2");
    expect(dialog()).toHaveTextContent("Closing this window leaves it running.");
    expect(screen.getByRole("button", { name: "Close (the run continues)" })).toBeInTheDocument();
    view.close();
    view.reopen();
    expect(await screen.findByText("Asked 0 of 2")).toBeInTheDocument();
    act(() => s.send("done", result({ queued: 2 })));
    expect(await screen.findByText("2 queued")).toBeInTheDocument();
    // Opened anew, a finished run is gone and the present preview is read.
    view.close();
    view.reopen();
    await ready();
    expect(view.confirmations()).toHaveLength(1);
  });

  it("announces the preview, once, in a region that is always there", async () => {
    renderDialog();
    expect(document.querySelector("[data-research-status]")).toHaveAttribute("role", "status");
    await ready();
    expect(announced()).toBe("Preview ready: 1 album, 1 request.");
  });
});

describe("waiting work after sending (spec 017)", () => {
  const queued = (over: object = {}) => ({
    workId: "w1", albumId: "a", albumLabel: "Title a", kind: "metadata.identify", state: "queued",
    batchId: "b", waitingForAgent: true, holder: null, ...over,
  });
  const send = async (view: ReturnType<typeof renderDialog>) => {
    await ready();
    fireEvent.click(sendButton());
    await screen.findByText("Finished");
    return view;
  };
  const set = (view: ReturnType<typeof renderDialog>, items: object[]) =>
    act(() => void view.qc.setQueryData(["research", "work"], items));

  it("says it waits for a prompt, with the instructions, until a listener arrives", async () => {
    const view = await send(renderDialog({ work: [queued()], eligible: ["helper"] }));
    expect(await screen.findByText(/Waiting for you to ask helper to start/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Copy instructions" })).toBeInTheDocument();
    set(view, [queued({ waitingForAgent: false })]);
    await waitFor(() => expect(screen.queryByRole("button", { name: "Copy instructions" })).toBeNull());
    expect(dialog()).not.toHaveTextContent("Waiting for you");
    set(view, [queued({ state: "claimed", waitingForAgent: false, holder: "helper" })]);
    await waitFor(() => expect(dialog()).toHaveTextContent("1 request held by helper."));
  });

  it("does not speak of another batch's requests", async () => {
    await send(renderDialog({ work: [queued({ batchId: "other" })], eligible: ["helper"] }));
    await tick();
    expect(screen.queryByRole("button", { name: "Copy instructions" })).toBeNull();
  });
});
