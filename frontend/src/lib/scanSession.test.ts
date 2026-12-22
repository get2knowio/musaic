/**
 * The one place a scan is started (spec 009, contracts/scan-start.md).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { decideStartupScan, rescanAll, resetScanSession, runStartupScan, startScan } from "@/lib/scanSession";
import { forgetScan, getScanActivity, noteScanEvent, resetScanActivity, scanFollowWanted } from "@/lib/scanActivity";
import { reloadAfterRestore } from "@/lib/restoreReload";
import { installScanServer, openedStreams, scanPosts, starts, type ScanServer } from "@/test/scanServer";

let server: ScanServer;
beforeEach(() => {
  resetScanSession();
  resetScanActivity();
  sessionStorage.clear();
  server = installScanServer();
});
afterEach(() => vi.unstubAllGlobals());

describe("decideStartupScan", () => {
  const statuses = ["idle", "running", "cancelling", "done", "aborted", "cancelled", "error"] as const;
  for (const exists of [true, false]) {
    for (const status of statuses) {
      const expected = !exists
        ? "none"
        : status === "idle"
          ? "start"
          : status === "running" || status === "cancelling"
            ? "join"
            : "none";
      it(`folder ${exists ? "there" : "not there"}, scan ${status}: ${expected}`, () => {
        expect(
          decideStartupScan(
            { exists },
            { status, total: 0, scanned: 0, error: null },
          ),
        ).toBe(expected);
      });
    }
  }
});

describe("startScan", () => {
  it("two calls in flight share one request, and the record is followed", async () => {
    const [a, b] = await Promise.all([startScan("startup"), startScan("folder-chosen")]);
    expect(starts(server)).toHaveLength(1);
    expect(a).toEqual({ outcome: "started" });
    expect(b).toEqual(a);
    expect(getScanActivity().phase).toBe("running");
    expect(scanFollowWanted()).toBe(true);
  });

  it("sends nothing while a scan is known to run", async () => {
    noteScanEvent({ type: "start", library_dir: "/music", total: 3, cached_count: 0, force: false });
    expect(await startScan("scan-again")).toEqual({ outcome: "joined" });
    expect(await rescanAll()).toEqual({ outcome: "joined" });
    expect(scanPosts(server)).toHaveLength(0);
  });

  it("scans a folder the server accepted although the old one's last events are still on their way", async () => {
    noteScanEvent({ type: "start", library_dir: "/old", total: 3, cached_count: 0, force: false });
    forgetScan(); // what saving the folder does
    expect(await startScan("folder-chosen")).toEqual({ outcome: "started" });
    expect(starts(server)).toHaveLength(1);
  });

  it("a refusal carries the server's reason, sends once and leaves the record", async () => {
    server.refusal = "A restore is running";
    noteScanEvent({ type: "cancelled", reason: "cancelled", phase: "walk", scanned: 0, total: 0, detail: "x" });
    const before = getScanActivity();
    expect(await startScan("scan-again")).toEqual({ outcome: "refused", reason: "A restore is running" });
    expect(scanPosts(server)).toHaveLength(1);
    expect(getScanActivity()).toBe(before);
    expect(scanFollowWanted()).toBe(false);
  });
});

describe("the startup scan after a database restore", () => {
  const config = { library_dir: "/music", exists: true };
  const reloaded = async () => {
    resetScanSession();
    resetScanActivity();
    return runStartupScan(config);
  };

  it("runs once although the server scanned before the restore", async () => {
    server.status = { status: "done", total: 1, scanned: 1, error: null };
    reloadAfterRestore("Restored.", () => {});
    expect(await reloaded()).toEqual({ outcome: "started" });
    expect(starts(server)).toHaveLength(1);

    server.status = { status: "done", total: 1, scanned: 1, error: null };
    expect(await reloaded()).toBeNull();
    expect(starts(server)).toHaveLength(1);
  });

  it("is still owed after a refusal, and joins a scan that runs", async () => {
    server.status = { status: "done", total: 1, scanned: 1, error: null };
    reloadAfterRestore("Restored.", () => {});
    server.refusal = "busy";
    expect(await reloaded()).toEqual({ outcome: "refused", reason: "busy" });
    server.refusal = null;
    server.status = { status: "running", total: 1, scanned: 0, error: null };
    expect(await reloaded()).toBeNull();
    expect(scanFollowWanted()).toBe(true);
    server.status = { status: "done", total: 1, scanned: 1, error: null };
    expect(await reloaded()).toBeNull();
    expect(starts(server)).toHaveLength(1);
  });
});

describe("rescanAll", () => {
  it("sends one rescan and then only follows", async () => {
    expect(await rescanAll()).toEqual({ outcome: "started" });
    expect(server.requests).toEqual(["POST /api/scan/rescan"]);
    expect(getScanActivity().phase).toBe("starting");
    expect(scanFollowWanted()).toBe(true);
    expect(openedStreams()).toHaveLength(0);
  });
});
