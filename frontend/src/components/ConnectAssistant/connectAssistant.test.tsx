/** Setting up an assistant for research (spec 017): reuse, grant, create, connect. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import ConnectAssistant from "@/components/ConnectAssistant";
import type { AssistantReadiness } from "@/lib/api";

const assistant = (name: string, over: Partial<AssistantReadiness> = {}): AssistantReadiness => ({
  id: `p_${name}`,
  name,
  setup: "authenticated",
  listening: { state: "never" },
  missingRights: [],
  eligible: true,
  ...over,
});

const json = (body: unknown) => new Response(JSON.stringify(body), { headers: { "content-type": "application/json" } });

function open(assistants: AssistantReadiness[]) {
  const sent: { url: string; method: string; body: unknown }[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      sent.push({ url, method: init?.method ?? "GET", body: init?.body ? JSON.parse(String(init.body)) : null });
      if (url === "/api/agent/research-readiness") return json({ assistants });
      if (url === "/api/agent/claude-desktop") return json({ route: "none", bundleSupported: false, claudeFound: false });
      if (url === "/api/agent/pairings") {
        return json({ id: "p_new", name: "New one", connect: { command: "/opt/musaic-cli", args: ["setup"] } });
      }
      return json({ id: url.split("/")[4] });
    }),
  );
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const onCreated = vi.fn();
  render(
    <QueryClientProvider client={qc}>
      <ConnectAssistant onCreated={onCreated} />
    </QueryClientProvider>,
  );
  const writes = () => sent.filter((s) => s.method !== "GET");
  return { sent, writes, onCreated };
}

/** The line saying an assistant may take the work; its name is set apart. */
const mayAlready = () =>
  screen.findByText((_, e) => e?.tagName === "P" && /Helper may already take this work/.test(e.textContent!));

const addForm = () => screen.queryByRole("form", { name: "Add an assistant" });
const text = () => document.body.textContent!;
/** Words that would promise what Musaic cannot know. */
const PROMISE = /will start|starts automatically|will begin|will pick|will be done/i;

afterEach(() => {
  vi.unstubAllGlobals();
  delete window.__musaicDesktop;
});

describe("connecting an assistant", () => {
  it("offers an assistant that may take work first, with no form open and nothing written", async () => {
    const view = open([assistant("Helper"), assistant("Other", { eligible: false, missingRights: ["proposal.submit"] })]);
    expect(await mayAlready()).toBeInTheDocument();
    const items = screen.getAllByRole("listitem").map((li) => li.textContent);
    expect(items[0]).toContain("Helper");
    expect(addForm()).toBeNull();
    expect(view.writes()).toEqual([]);
  });

  it("names exactly the right that is lacking and grants it on request", async () => {
    const view = open([assistant("Narrow", { eligible: false, missingRights: ["proposal.submit"] })]);
    const item = await screen.findByRole("listitem");
    expect(item).toHaveTextContent("It lacks: Suggest fixes for you to review.");
    expect(item).not.toHaveTextContent("Read your library");
    expect(view.writes()).toEqual([]);
    fireEvent.click(within(item).getByRole("button", { name: "Grant to Narrow" }));
    await waitFor(() =>
      expect(view.writes()).toEqual([
        { url: "/api/agent/pairings/p_Narrow/research-rights", method: "POST", body: null },
      ]),
    );
    expect(screen.getByText("No other right is given.")).toBeInTheDocument();
  });

  it("creates only on request, with the two research rights and no others", async () => {
    const view = open([assistant("Helper")]);
    fireEvent.click(await screen.findByRole("button", { name: "Add a different assistant" }));
    const form = addForm()!;
    expect(within(form).queryAllByRole("checkbox")).toEqual([]);
    expect(form).toHaveTextContent("Read your library");
    expect(form).toHaveTextContent("Suggest fixes for you to review");
    const none = within(form).getByText("No other right is given.");
    expect(none.textContent).toBe("No other right is given.");
    fireEvent.change(within(form).getByLabelText("Assistant name"), { target: { value: " New one " } });
    fireEvent.click(within(form).getByRole("button", { name: "Add assistant" }));
    await waitFor(() => expect(view.onCreated).toHaveBeenCalledWith("New one"));
    expect(view.writes()).toEqual([
      { url: "/api/agent/pairings", method: "POST", body: { name: "New one", scopes: ["library.read", "proposal.submit"] } },
    ]);
  });

  it("adds one assistant however fast the form is sent twice", async () => {
    const view = open([]);
    const form = await screen.findByRole("form", { name: "Add an assistant" });
    fireEvent.change(within(form).getByLabelText("Assistant name"), { target: { value: "New one" } });
    act(() => {
      form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
      form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    });
    await waitFor(() => expect(view.onCreated).toHaveBeenCalled());
    expect(view.writes()).toHaveLength(1);
  });

  it("opens the form when there is no assistant yet, and gives the command and manual steps outside the desktop app", async () => {
    open([]);
    const form = await screen.findByRole("form", { name: "Add an assistant" });
    expect(text()).not.toContain("Connect Claude Desktop");
    fireEvent.change(within(form).getByLabelText("Assistant name"), { target: { value: "New one" } });
    fireEvent.click(within(form).getByRole("button", { name: "Add assistant" }));
    expect(await screen.findByText("/opt/musaic-cli setup")).toBeInTheDocument();
    expect(text()).toContain("not verified");
    expect(screen.queryByRole("heading", { name: "Connect Claude Desktop" })).toBeNull();
    expect(text()).not.toMatch(PROMISE);
  });

  it("offers the Claude Desktop step in the desktop app", async () => {
    window.__musaicDesktop = { connectClaude: true };
    open([assistant("Helper", { setup: "added" })]);
    expect(await screen.findByRole("heading", { name: "Connect Claude Desktop" })).toBeInTheDocument();
  });

  it("says work may be taken at once only of one that is listening now", async () => {
    open([assistant("Helper", { listening: { state: "last", at: "2026-12-25T10:00:00Z" } })]);
    await mayAlready();
    expect(text()).toContain("Last listened");
    expect(text()).toContain("Work begins when you ask your assistant.");
    expect(text()).not.toMatch(PROMISE);
    expect(text()).not.toContain("at once");
  });

  it("says so of one that is listening now", async () => {
    open([assistant("Helper", { listening: { state: "now" } })]);
    expect(await screen.findByText(/Listening now/)).toBeInTheDocument();
    expect(text()).toContain("It may take the work at once.");
  });

  it("tells a collector what to do for one added earlier that never connected, with no secret", async () => {
    open([assistant("Helper", { setup: "added" })]);
    expect(await screen.findByText(/its program has not connected\. Run Musaic's setup/)).toBeInTheDocument();
    expect(text()).toContain("musaic-cli setup");
    expect(text()).toContain("revoke Helper in Settings, Assistants, and add it again");
    expect(text()).toContain("shows and asks for no secret");
  });

  it("says in the desktop app what the command sets up, and what any other program needs", async () => {
    window.__musaicDesktop = { connectClaude: true };
    open([]);
    const form = await screen.findByRole("form", { name: "Add an assistant" });
    fireEvent.change(within(form).getByLabelText("Assistant name"), { target: { value: "New one" } });
    fireEvent.click(within(form).getByRole("button", { name: "Add assistant" }));
    expect(await screen.findByText("Claude Code, or another program")).toBeInTheDocument();
    expect(text()).toContain("To set up Claude Code or Claude Desktop from a terminal");
    expect(text()).toContain("Any other program: Musaic cannot set it up and has not verified it.");
    expect(screen.getByText("/opt/musaic-cli mcp")).toBeInTheDocument();
  });
});
