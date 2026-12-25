import type { ReactNode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, expect, it, vi } from "vitest";
import { ResearchGroup } from "./ResearchGroup";
import type { Job } from "@/lib/types";
import type { ResearchItem } from "@/lib/api";
import { preview } from "@/components/ResearchAllDialog/harness";

afterEach(() => vi.unstubAllGlobals());

const job: Job = {
  id: "group",
  album_id: "album",
  album_path: "",
  album_title: "First Light",
  job_type: "metadata+cover",
  hint: "",
  status: "completed",
  result: { delegated: true },
  error: null,
  acted_on_action: null,
  created_at: "",
  started_at: null,
  completed_at: null,
  acted_on_at: null,
};
const metadata: ResearchItem = {
  id: "metadata",
  kind: "metadata.identify",
  state: "awaiting_review",
  revision: 3,
  validation: "verified",
  digest: "result",
  note: null,
  historicalResult: null,
  result: {
    outcome: "proposal",
    evidence: [
      {
        source: "urn:fixture:sleeve",
        claim: "Recorded sleeve credit",
        retrievedAt: "2026-11-20",
        limitations: [],
      },
    ],
    confidence: 0.9,
    uncertainties: [],
    recommendation: { type: "metadata" },
  },
};

it.each(["failed", "cancelled"] as const)(
  "retrying a %s request says that it sends to the assistant, and takes its own activation",
  async (state) => {
    const decision = vi.fn();
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string, init?: RequestInit) => {
        if (url.endsWith("/decision")) {
          decision(JSON.parse(String(init?.body)));
          return Response.json({ ok: true });
        }
        return Response.json([{ ...metadata, state }]);
      }),
    );
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <MemoryRouter>
          <ResearchGroup job={job} />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    const retry = await screen.findByRole("button", { name: "Send to assistant again" });
    expect(decision).not.toHaveBeenCalled();
    fireEvent.click(retry);
    await waitFor(() => expect(decision).toHaveBeenCalledWith(expect.objectContaining({ action: "retry" })));
  },
);

it.each([
  ["review_interrupted_check_backup_and_refresh", "failed", /Musaic stopped during this edit/],
  ["legacy_result_unconverted", "awaiting_review", /Historical result/],
])("says %s once, in words", async (code, state, words) => {
  vi.stubGlobal("fetch", vi.fn(async () => Response.json([{ ...metadata, state, note: code }])));
  const status = state === "failed" ? "failed" : "completed";
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MemoryRouter>
        <ResearchGroup job={{ ...job, status, error: code }} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(await screen.findByText(words)).toBeTruthy();
  expect(screen.queryByText(code)).toBeNull();
});

it("shows both children and sends the exact preview digest and revision only after approval", async () => {
  const decision = vi.fn();
  const fetcher = vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith("/groups/group"))
      return Response.json([
        metadata,
        {
          ...metadata,
          id: "art",
          kind: "cover.research",
          state: "queued",
          digest: null,
          result: null,
        },
      ]);
    if (url.endsWith("/preview/result"))
      return Response.json({
        revision: 4,
        digest: "preview",
        diff: {
          files: [{ from: "01 First Light.flac", to: "02 First Light.flac" }],
          tags: [
            { scope: "album", field: "artist", before: "Old", after: "New" },
          ],
        },
      });
    if (url.endsWith("/decision")) {
      decision(JSON.parse(String(init?.body)));
      return Response.json({ ok: true });
    }
    throw new Error("Unexpected request " + url);
  });
  vi.stubGlobal("fetch", fetcher);
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ResearchGroup job={job} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Identify the release")).toBeTruthy();
  expect(screen.getByText("Find cover art")).toBeTruthy();
  fireEvent.click(screen.getByText("Evidence (1)"));
  expect(screen.getByText(/Recorded sleeve credit/)).toBeTruthy();
  expect(
    screen.queryByRole("button", { name: "Apply reviewed changes" }),
  ).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Preview changes" }));
  expect(await screen.findByText(/Old → New/)).toBeTruthy();
  expect(screen.getByText(/01 First Light.flac → 02 First Light.flac/)).toBeTruthy();
  expect(decision).not.toHaveBeenCalled();
  fireEvent.click(
    screen.getByRole("button", { name: "Apply reviewed changes" }),
  );
  await waitFor(() =>
    expect(decision).toHaveBeenCalledWith({
      action: "apply",
      revision: 4,
      digest: "result",
      previewDigest: "preview",
    }),
  );
});

const show = (node: ReactNode) =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MemoryRouter>{node}</MemoryRouter>
    </QueryClientProvider>,
  );

it("takes a group id with its album and no job card", async () => {
  const fetcher = vi.fn(async (_url: string) => Response.json([{ ...metadata, state: "failed" }]));
  vi.stubGlobal("fetch", fetcher);
  show(<ResearchGroup groupId="batched" albumId="album" title="First Light" />);
  expect(await screen.findByRole("button", { name: "Send to assistant again" })).toBeTruthy();
  expect(String(fetcher.mock.calls[0][0])).toBe("/api/research/groups/batched");
  expect(screen.getByRole("link", { name: "First Light" }).getAttribute("href")).toBe("/library/album");
});

it.each([
  ["awaiting_review", ["Discard result"], ["Preview changes"]],
  ["failed", [], ["Send to assistant again"]],
  ["queued", ["Cancel request"], ["Preview changes", "Send to assistant again"]],
] as const)("a %s request of a Missing album offers nothing that touches files", async (state, kept, gone) => {
  vi.stubGlobal("fetch", vi.fn(async () => Response.json([{ ...metadata, state, changeId: "c1" }])));
  show(<ResearchGroup groupId="g" albumId="album" missing />);
  expect(await screen.findByText(/folder is missing/i)).toBeTruthy();
  for (const name of kept) expect(await screen.findByRole("button", { name })).toBeTruthy();
  for (const name of gone) expect(screen.queryByRole("button", { name })).toBeNull();
  expect(screen.queryByRole("button", { name: "Undo change" })).toBeNull();
});

const shown = (
  items: ResearchItem[],
  extra: (url: string, init?: RequestInit) => Response | undefined = () => undefined,
  onCompare?: (albumId: string) => void,
) => {
  const sent: { url: string; body: unknown }[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      if (init?.method === "POST") sent.push({ url, body: init.body ? JSON.parse(String(init.body)) : null });
      const own = extra(url, init);
      if (own) return own;
      if (url === "/api/research/work") return Response.json([]);
      return Response.json(items);
    }),
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MemoryRouter>
        <ResearchGroup job={job} onCompare={onCompare} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return sent;
};

it("says who wrote a suggestion, its evidence and what it was unsure of", async () => {
  shown([
    {
      ...metadata,
      contributor: { name: "Claude", removed: false },
      result: { ...metadata.result!, uncertainties: ["The year is a guess."] },
    },
  ]);
  expect(await screen.findByText("From Claude.")).toBeInTheDocument();
  expect(screen.getByText("Evidence (1)")).toBeInTheDocument();
  expect(screen.getByText(/The year is a guess\./)).toBeInTheDocument();
});

it.each([
  [{ name: "Claude", removed: true }, "From Claude (removed)."],
  [null, "Made by Musaic itself, not by an assistant."],
])("says of contributor %j: %s", async (contributor, words) => {
  shown([{ ...metadata, contributor }]);
  expect(await screen.findByText(words)).toBeInTheDocument();
});

it("claims no difference before the preview, and counts them after it", async () => {
  shown([metadata], (url) =>
    url.includes("/preview/")
      ? Response.json({
          digest: "p", revision: 3,
          diff: {
            tags: [
              { scope: "album", field: "album_artist", before: "Old", after: "New" },
              { scope: "album", field: "genre", before: null, after: "Jazz" },
            ],
            files: [],
          },
        })
      : undefined,
  );
  await screen.findByRole("button", { name: "Preview changes" });
  expect(screen.queryByText(/differ/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Preview changes" }));
  expect(await screen.findByText("1 value differs from what is stored or on disk.")).toBeInTheDocument();
  expect(screen.getByText(/genre: \(empty\)/)).toBeInTheDocument();
});

it("says a changed album in words, and asks again through a new preview, not a retry", async () => {
  const sent = shown([{ ...metadata, state: "cancelled", digest: null, result: null, note: "stale_context" }]);
  expect(await screen.findByText(/The album changed after this was asked/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Send to assistant again" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Ask again" }));
  expect(await screen.findByRole("dialog", { name: "Research this album" })).toBeInTheDocument();
  await waitFor(() => expect(sent.map((s) => s.url)).toContain("/api/research/preview"));
  expect(sent[0]!.body).toMatchObject({ scope: { kind: "album", album_id: "album" } });
  expect(sent.some((s) => s.url.endsWith("/decision"))).toBe(false);
});

it("offers the comparison by hand when asking again finds no assistant", async () => {
  const onCompare = vi.fn();
  shown(
    [{ ...metadata, state: "cancelled", digest: null, result: null, note: "stale_context" }],
    (url) => (url === "/api/research/preview" ? Response.json(preview({ assistants: [] })) : undefined),
    onCompare,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Ask again" }));
  fireEvent.click(await screen.findByRole("button", { name: /Compare editions/ }));
  expect(onCompare).toHaveBeenCalledWith("album");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

it("gives the assistant's note as the assistant's", async () => {
  shown([{ ...metadata, state: "failed", digest: null, result: null, note: "BUSY: nothing to read" }]);
  expect(await screen.findByText("The assistant said: BUSY: nothing to read")).toBeInTheDocument();
});
