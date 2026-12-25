/**
 * The dialog over stubbed `research` routes: every request is recorded, a
 * preview is answered from `previews` and a confirmation from `confirm`.
 */
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { vi } from "vitest";

import ResearchAllDialog from "@/components/ResearchAllDialog";
import { makeAlbum } from "@/test/fixtures";
import { afterScanStatus } from "@/test/researchAfterScan";
import type { AfterScanStatus, ResearchConfirmResult, ResearchAllPreview, ResearchScope } from "@/lib/types";

export const assistant = (name: string, may = true) => ({
  pairing_id: `p_${name}`,
  name,
  may_take_work: may,
  listening: false,
  permissions: [
    { kind: "library.read", decision: "allow" },
    { kind: "proposal.submit", decision: may ? "allow" : "refuse" },
  ],
});

export const row = (id: string, ...kinds: ("identification" | "metadata" | "artwork")[]) => ({
  album_id: id,
  title: `Title ${id}`,
  artist: `Artist ${id}`,
  questions: kinds.map((kind) => ({ kind, edition: false, already_requested: false })),
});

/** A preview whose counts are those of its rows. */
export function preview(over: Partial<ResearchAllPreview> = {}): ResearchAllPreview {
  const rows = over.rows ?? [row("a", "identification")];
  const count = (kind: string) => rows.flatMap((r) => r.questions).filter((q) => q.kind === kind).length;
  return {
    preview_id: "one",
    albums: rows.length,
    questions: { identification: count("identification"), metadata: count("metadata"), artwork: count("artwork") },
    already_requested: 0,
    rows,
    exclusions: [],
    shared: ["album_title", "artist", "track_titles", "file_names", "hint"],
    assistants: [assistant("helper")],
    confirmable: true,
    not_confirmable_reason: null,
    hint_limit: 1000,
    ...over,
  };
}

export const result = (over: Partial<ResearchConfirmResult> = {}): ResearchConfirmResult => ({
  batch_id: "b",
  queued: 1,
  already_requested: 0,
  settled: 0,
  blocked: 0,
  failed: 0,
  blocked_albums: [],
  failed_albums: [],
  ...over,
});

export const frame = (event: string, data: unknown) => `event: ${event}\ndata: ${JSON.stringify(data)}\n\n`;

/** A confirmation's answer that the test writes to as it likes. */
export function stream() {
  let controller!: ReadableStreamDefaultController<Uint8Array>;
  const body = new ReadableStream<Uint8Array>({ start: (c) => void (controller = c) });
  return {
    response: new Response(body, { headers: { "content-type": "text/event-stream" } }),
    send: (event: string, data: unknown) => controller.enqueue(new TextEncoder().encode(frame(event, data))),
    end: () => controller.close(),
    drop: () => controller.error(new TypeError("network error")),
  };
}

export const finished = (r = result()) =>
  new Response(frame("start", { batch_id: r.batch_id, total: r.queued }) + frame("done", r), {
    headers: { "content-type": "text/event-stream" },
  });

export const refusal = (status: number, detail: string) =>
  new Response(JSON.stringify({ detail }), { status, headers: { "content-type": "application/json" } });

export interface Sent {
  url: string;
  body: Record<string, unknown>;
}

export interface Options {
  scope?: ResearchScope;
  title?: string;
  /** Answered in turn; the last one again after that. */
  previews?: ResearchAllPreview[];
  /** One per confirmation, in turn. */
  confirms?: (Response | Promise<Response>)[];
  /** Answers the `/api/agent/...` requests setup makes. */
  agent?: (url: string, init?: RequestInit) => Response;
  /** The delegated work list. */
  work?: unknown[];
  /** The assistants that may take work, for the waiting words. */
  eligible?: string[];
  /** Research after scans, as its status route answers. */
  afterScan?: AfterScanStatus;
}

export function renderDialog(opts: Options = {}) {
  const sent: Sent[] = [];
  const previews = [...(opts.previews ?? [preview()])];
  const confirms = [...(opts.confirms ?? [finished()])];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      sent.push({ url: String(url), body: init?.body ? JSON.parse(String(init.body)) : {} });
      if (url === "/api/research/preview") {
        const p = previews.length > 1 ? previews.shift()! : previews[0]!;
        return new Response(JSON.stringify(p), { headers: { "content-type": "application/json" } });
      }
      if (url === "/api/research/after-scan") {
        return Response.json(opts.afterScan ?? afterScanStatus({ canEnable: false }));
      }
      if (url === "/api/research/work") return Response.json(opts.work ?? []);
      if (url === "/api/agent/research-readiness" && !opts.agent) {
        return Response.json({ assistants: (opts.eligible ?? []).map((name) => ({ name, eligible: true })) });
      }
      if (String(url).startsWith("/api/agent/")) return opts.agent!(String(url), init);
      const next = confirms.shift();
      if (!next) return refusal(500, "no more answers");
      const response = await next;
      // As the browser does, an aborted request fails its body's reads.
      if (init?.signal?.aborted) throw new DOMException("aborted", "AbortError");
      return response;
    }),
  );
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["albums-snapshot"], [makeAlbum({ id: "a", title: "Title a" }), makeAlbum({ id: "b", title: "Title b" })]);
  const onClose = vi.fn();
  const onCompare = vi.fn();
  const request = { scope: opts.scope ?? { kind: "all" as const }, title: opts.title ?? "Research all unresolved albums" };
  const ui = (open: boolean) => (
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <button type="button">opener</button>
        <ResearchAllDialog request={open ? request : null} onClose={onClose} onCompare={onCompare} />
      </MemoryRouter>
    </QueryClientProvider>
  );
  const view = render(ui(true));
  return {
    qc,
    sent,
    unmount: view.unmount,
    onClose,
    onCompare,
    close: () => view.rerender(ui(false)),
    reopen: () => view.rerender(ui(true)),
    previews: () => sent.filter((s) => s.url === "/api/research/preview"),
    confirmations: () => sent.filter((s) => s.url === "/api/research/confirm"),
  };
}

export const dialog = () => screen.getByRole("dialog");
export const sendButton = () => screen.getByRole("button", { name: /^Send \d+ requests?$/ });
/** The dialog's one announcement region. */
export const announced = () => document.querySelector("[data-research-status]")!.textContent;
