/** Covers for the albums selected in Review (spec 021). */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, within } from "@testing-library/react";

import { renderReview } from "@/test/reviewHarness";
import { albumRow, findingItem, snapshot } from "@/test/reviewSnapshot";
import { coverStatus } from "@/test/covers";
import { clearSelection } from "@/lib/reviewSelection";

afterEach(() => {
  clearSelection();
  vi.unstubAllGlobals();
});

const offer = () => screen.queryByRole("button", { name: "Add covers to the selected…" });

async function ticked(state: "active" | "paused") {
  const h = renderReview(snapshot({ albums: [albumRow("a", [findingItem(1, "a")])] }), {
    answers: { "/api/cover-rule/runs": { runs: [] } },
  });
  await act(async () => {
    h.qc.setQueryData(["cover-rule"], coverStatus({ state }));
    await new Promise((done) => setTimeout(done, 5));
  });
  fireEvent.click(within(document.querySelector<HTMLElement>("[data-review-list]")!).getByRole("checkbox"));
  return h;
}

describe("the cover rule in Review", () => {
  it("offers a list of the selected albums while the rule is on, and only asks on a click", async () => {
    const h = await ticked("active");
    expect(h.sent).toEqual([]);
    fireEvent.click(offer()!);
    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveTextContent("1 selected album");
  });

  it("offers nothing while it is not on", async () => {
    await ticked("paused");
    expect(offer()).toBeNull();
  });
});
