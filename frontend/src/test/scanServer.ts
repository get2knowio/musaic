/**
 * A fake of the scan routes for tests: records every request and lets a test
 * say what `GET /api/scan/status` and the start routes answer.
 */
import { vi } from "vitest";

import { MockEventSource } from "@/test/setup";
import type { Album } from "@/lib/types";

export interface ScanServer {
  /** `"METHOD url"` of every fetch, in order. */
  requests: string[];
  albums: Album[];
  libraryDir: string;
  status: { status: string; total: number; scanned: number; error: string | null };
  /** When set, a start or rescan is refused with this reason (409). */
  refusal: string | null;
  cancelOutcome: string;
}

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

export function installScanServer(albums: Album[] = []): ScanServer {
  const server: ScanServer = {
    requests: [],
    albums,
    libraryDir: "/music",
    status: { status: "idle", total: 0, scanned: 0, error: null },
    refusal: null,
    cancelOutcome: "requested",
  };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: string, init?: RequestInit) => {
      const url = String(input);
      server.requests.push(`${init?.method ?? "GET"} ${url}`);
      if (url === "/api/scan/status") return json(server.status);
      if (url === "/api/scan/start" || url === "/api/scan/rescan") {
        if (server.refusal) return json({ detail: server.refusal }, 409);
        server.status = { status: "running", total: 0, scanned: 0, error: null };
        return json(url === "/api/scan/start" ? server.status : { status: "scan started", library_dir: server.libraryDir });
      }
      if (url === "/api/scan/cancel") {
        return json({ outcome: server.cancelOutcome, scan: { status: "cancelling" } });
      }
      return json({
        albums: server.albums,
        count: server.albums.length,
        library_dir: server.libraryDir,
        scanned_at: 1,
      });
    }),
  );
  return server;
}

export const starts = (s: ScanServer) => s.requests.filter((r) => r === "POST /api/scan/start");
export const rescans = (s: ScanServer) => s.requests.filter((r) => r === "POST /api/scan/rescan");
export const scanPosts = (s: ScanServer) =>
  s.requests.filter((r) => r === "POST /api/scan/start" || r === "POST /api/scan/rescan");
export const openedStreams = () =>
  MockEventSource.instances.filter((e) => e.url.startsWith("/api/scan/stream"));
export const follows = () => MockEventSource.instances.filter((e) => e.url === "/api/scan/follow");
/** The follow stream being read now. */
export const liveFollow = () => follows().filter((e) => !e.closed).at(-1);
