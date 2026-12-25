/**
 * The batch dialog over stubbed routes: every request is recorded, and each
 * route is answered by what the test gives (spec 016).
 */
import { act, render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { vi } from "vitest";

import BatchDialog, { type BatchRequest } from "@/components/BatchDialog";
import { acceptance, batchDetail, result, totals } from "@/test/batches";
import { snapshot } from "@/test/reviewSnapshot";
import type { AlbumBatchDetail, BatchPage, BatchTotals } from "@/lib/types";
import type { BatchOption } from "@/lib/albumBatch";

export const ALL: BatchOption = { key: "all", name: "All matching albums", request: { scope: "all" } };
export const CATEGORY: BatchOption = {
  key: "category",
  name: "This category: No cover art (2 albums)",
  request: { scope: "category", filter: "check:no-cover-art" },
};

export interface Sent {
  method: string;
  url: string;
  body: Record<string, unknown>;
}

type Answer = Response | Promise<Response> | Error;

export const json = (body: unknown, status = 200) =>
  new Response(status === 204 ? null : JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });

export const refusal = (status: number, keys: Record<string, string>, detail = "No.") =>
  json({ detail, ...keys }, status);

export interface Options {
  options?: BatchOption[];
  /** One per preparation, the last again after that. */
  pages?: BatchPage[];
  /** The page asked for by offset and sort. */
  page?: (offset: number, sort: string) => BatchPage | Answer;
  /** One per change of the selection, in turn. */
  selects?: (Answer | BatchTotals)[];
  approvals?: Answer[];
  run?: () => AlbumBatchDetail;
}

export function renderBatch(opts: Options = {}) {
  const sent: Sent[] = [];
  const pages = [...(opts.pages ?? [acceptance()])];
  const selects = [...(opts.selects ?? [])];
  const approvals = [...(opts.approvals ?? [json({ batch_id: "b1" }, 202)])];
  const run =
    opts.run ??
    (() =>
      batchDetail([result("ti", "Tides", { outcome: null, save_id: null })], { state: "running", counts: {} }));
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const path = String(url);
      sent.push({ method, url: path, body: init?.body ? JSON.parse(String(init.body)) : {} });
      let answer: Answer | undefined;
      if (method === "POST" && path === "/api/review/batches") {
        answer = json(pages.length > 1 ? pages.shift() : pages[0], 201);
      } else if (method === "GET" && path.startsWith("/api/review/batches/")) {
        const query = new URL(path, "http://x").searchParams;
        const offset = Number(query.get("offset") ?? 0);
        const page = opts.page?.(offset, query.get("sort") ?? "artist") ?? { ...pages[0]!, offset };
        answer = page instanceof Response || page instanceof Promise || page instanceof Error ? page : json(page);
      } else if (method === "PATCH") {
        const next = selects.shift();
        answer =
          next === undefined
            ? json({ totals: totals(3, 4, 8, 1, "d2") })
            : next instanceof Response || next instanceof Promise || next instanceof Error
              ? next
              : json({ totals: next });
      } else if (method === "DELETE") {
        answer = json(null, 204);
      } else if (path.endsWith("/approve")) {
        answer = approvals.shift() ?? json({ batch_id: "b1" }, 200);
      } else if (path.endsWith("/stop")) {
        answer = json({ batch_id: "b1" }, 202);
      } else if (path.startsWith("/api/album-batches/")) {
        answer = json({ batch: run() });
      } else if (path === "/api/album-batches") {
        answer = json({ batches: [run()] });
      }
      if (answer instanceof Error) throw answer;
      return (await answer) ?? json({ detail: "no" }, 404);
    }),
  );
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["review"], snapshot());
  const onClose = vi.fn();
  const request = (over: Partial<BatchRequest> = {}): BatchRequest => ({
    options: opts.options ?? [ALL],
    initial: (opts.options ?? [ALL])[0]!.key,
    view: "all",
    ...over,
  });
  const first = request();
  const ui = (value: BatchRequest | null) => (
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <button type="button">opener</button>
        <BatchDialog request={value} onClose={onClose} />
      </MemoryRouter>
    </QueryClientProvider>
  );
  const view = render(ui(first));
  const of = (method: string, ends: string | RegExp) =>
    sent.filter((s) => s.method === method && (typeof ends === "string" ? s.url === ends : ends.test(s.url)));
  return {
    qc,
    sent,
    onClose,
    close: () => view.rerender(ui(null)),
    reopen: (over: Partial<BatchRequest>) => view.rerender(ui(request(over))),
    prepares: () => of("POST", "/api/review/batches"),
    selects: () => of("PATCH", /batches/),
    discards: () => of("DELETE", /batches/),
    approvals: () => of("POST", /\/approve$/),
    pageReads: () => of("GET", /\/api\/review\/batches\//),
  };
}

export const dialog = () => screen.getByRole("dialog");
export const approve = () => screen.getByRole("button", { name: /^Approve/ });
export const box = (name: string) => screen.getByRole("checkbox", { name });
export const announced = () => document.querySelector("[data-batch-status]")!.textContent;
export const shownTotals = () =>
  Object.fromEntries(
    [...document.querySelectorAll("[data-batch-totals] > div")].map((d) => [
      d.querySelector("dt")!.textContent,
      d.querySelector("dd")!.textContent,
    ]),
  );
export const listed = () => within(screen.getByRole("list", { name: "Albums in this batch" }));
/** Let what was asked be answered and drawn. */
export const settle = () => act(async () => void (await new Promise((r) => setTimeout(r, 15))));
