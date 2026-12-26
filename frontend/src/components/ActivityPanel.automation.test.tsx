/** The rule's runs in Activity (spec 020, FR-030): counts, outcomes, evidence, pause and resume. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

import AutomationRuns from "@/components/AutomationRuns";
import { automationStatus, counts, run, runAlbum, runDetail } from "@/test/automation";
import { serveAutomation, type Answer } from "@/test/automationServer";

afterEach(() => vi.unstubAllGlobals());

const ALBUMS = [
  runAlbum(),
  runAlbum({
    albumId: "a2",
    title: "Twins",
    outcome: "not_unique",
    release: undefined,
    agreed: undefined,
    compared: undefined,
  }),
  runAlbum({ albumId: null, title: "Gone One", outcome: "gone", release: undefined, agreed: undefined, compared: undefined }),
  runAlbum({
    albumId: "a4",
    title: "Kept",
    outcome: "excluded",
    reason: "rejected",
    release: undefined,
    agreed: undefined,
    compared: undefined,
  }),
];

function setup(extra: Record<string, Answer> = {}) {
  const server = serveAutomation({
    "/api/automation": automationStatus({ status: "active" }),
    "/api/automation/runs": { runs: [run({ counts: counts({ confirmed: 1, notUnique: 1, gone: 1, excluded: 1 }) })] },
    "/api/automation/runs/r1": runDetail(ALBUMS),
    "POST /api/automation/pause": automationStatus({ status: "paused" }),
    ...extra,
  });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const navigated = vi.fn();
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <AutomationRuns onNavigate={navigated} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return { ...server, qc, navigated };
}

const region = () => screen.getByRole("region", { name: "Automation rule" });

describe("the rule's runs in Activity", () => {
  it("lists a run with rule, time, state and counts", async () => {
    setup();
    const list = await screen.findByRole("list", { name: "Automation runs" });
    for (const words of [
      /Confirm a uniquely evidenced release/,
      /After a scan/,
      /Done/,
      /4 albums: 1 confirmed, 3 not confirmed/,
    ]) {
      expect(list).toHaveTextContent(words);
    }
  });

  it("shows each album with outcome, reason and evidence in plain words, and opens it from its row", async () => {
    const { navigated } = setup();
    fireEvent.click(await screen.findByRole("button", { name: /Show albums/ }));
    const albums = await screen.findByRole("list", { name: /Albums of the run/ });
    const rows = within(albums).getAllByRole("listitem");
    expect(rows[0]).toHaveTextContent(/Lantern.*Confirmed/);
    expect(rows[0]).toHaveTextContent(/1999-03-02.*GB.*Harbor/);
    expect(rows[0]).toHaveTextContent(/Agreed: album artist, album title, track count per disc, track titles and order, durations/);
    expect(rows[1]).toHaveTextContent(/two or more releases fit equally/i);
    expect(rows[3]).toHaveTextContent(/you rejected a match for it/i);
    const link = within(rows[0]!).getByRole("link", { name: "Lantern" });
    expect(link).toHaveAttribute("href", "/library/a1");
    fireEvent.click(link);
    expect(navigated).toHaveBeenCalled();
    expect(rows[2]).toHaveTextContent(/Gone One/);
    expect(rows[2]).toHaveTextContent(/No longer in the library/);
    expect(within(rows[2]!).queryByRole("link")).toBeNull();
  });

  it("pauses and resumes", async () => {
    let state = "active";
    const { writes } = setup({
      "/api/automation": () => automationStatus({ status: state as "active" }),
      "POST /api/automation/resume": automationStatus({ status: "active" }),
    });
    fireEvent.click(await screen.findByRole("button", { name: "Pause" }));
    state = "paused";
    await waitFor(() => expect(writes()).toEqual(["POST /api/automation/pause"]));
  });

  it("keeps the focus in the card when Pause gives way to Resume", async () => {
    let state = "active";
    const { qc } = setup({ "/api/automation": () => automationStatus({ status: state as "active" }) });
    const pause = await screen.findByRole("button", { name: "Pause" });
    pause.focus();
    fireEvent.click(pause);
    expect(pause).toBeEnabled();
    state = "paused";
    await act(() => qc.refetchQueries({ queryKey: ["automation"] }));
    await screen.findByRole("button", { name: "Resume" });
    expect(region().contains(document.activeElement)).toBe(true);
  });

  it("says why an unfinished run waits", async () => {
    setup({ "/api/automation/runs": { runs: [run({ state: "owed", waiting: "offline", counts: counts({ pending: 2 }) })] } });
    await waitFor(() => expect(region()).toHaveTextContent(/Waiting.*Musaic is offline/));
  });

  it.each([
    [1, /1 album: 1 confirmed/],
    [2, /2 albums: 2 confirmed/],
  ])("%i albums", async (n, words) => {
    setup({ "/api/automation/runs": { runs: [run({ counts: counts({ confirmed: n }) })] } });
    await waitFor(() => expect(region()).toHaveTextContent(words));
  });

  it("is absent with nothing to say", async () => {
    setup({ "/api/automation": automationStatus({ status: "off", mode: "assisted" }), "/api/automation/runs": { runs: [] } });
    await new Promise((done) => setTimeout(done, 30));
    expect(screen.queryByRole("region", { name: "Automation rule" })).toBeNull();
  });
});
