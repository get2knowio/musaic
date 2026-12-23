/**
 * The explanation of the AcoustID key and the fingerprinting status line in
 * Settings.
 */
import { afterEach, beforeEach, describe, it, expect, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import AcoustidKeyExplanation from "@/components/AcoustidKeyExplanation";
import SettingsPage from "@/pages/Settings";
import { fingerprintStatusLine } from "@/lib/fingerprintStatus";
import type { AppSettings } from "@/lib/api";
import type { FingerprintPoolStatus } from "@/lib/types";

beforeEach(() => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response("{}", { status: 404 })),
  );
});
afterEach(() => vi.unstubAllGlobals());

const settings = (keySet: boolean) => ({ acoustid_api_key_set: keySet }) as AppSettings;

const pool = (over: Partial<FingerprintPoolStatus> = {}): FingerprintPoolStatus => ({
  status: "idle",
  library_dir: null,
  total: 0,
  completed: 0,
  errors: 0,
  current_album_id: null,
  started_at: null,
  completed_at: null,
  skip_reason: null,
  ...over,
});

describe("AcoustidKeyExplanation", () => {
  it("explains what a key improves and links to the key field in Settings", () => {
    render(
      <MemoryRouter>
        <AcoustidKeyExplanation />
      </MemoryRouter>,
    );
    expect(document.body).toHaveTextContent("match albums by their audio when names and tags are not enough");
    expect(document.body).toHaveTextContent("free for non-commercial use");
    expect(screen.getByRole("link", { name: "Add a key in Settings" })).toHaveAttribute(
      "href",
      "/settings#acoustid-key",
    );
  });
});

describe("fingerprintStatusLine", () => {
  it("says nothing until the key flag is known", () => {
    expect(fingerprintStatusLine(undefined, pool())).toBeNull();
  });

  it("no key: says albums are not matched by their audio", () => {
    const s = fingerprintStatusLine(false, pool({ status: "done", completed: 3 }));
    expect(s?.tone).toBe("warn");
    expect(s?.text).toContain("No AcoustID key is set, so albums are not matched by their audio.");
  });

  it("no key while fingerprints are computed: says they cannot be looked up", () => {
    const s = fingerprintStatusLine(false, pool({ status: "running", total: 10, completed: 4 }));
    expect(s?.text).toContain("(4 of 10)");
    expect(s?.text).toContain("cannot be looked up without a key");
  });

  it("with a key: running shows N of M", () => {
    expect(fingerprintStatusLine(true, pool({ status: "running", total: 12, completed: 5 }))?.text).toBe(
      "Fingerprinting albums: 5 of 12.",
    );
  });

  it("with a key: done, with skipped albums counted", () => {
    expect(fingerprintStatusLine(true, pool({ status: "done", completed: 12, errors: 2 }))).toEqual({
      tone: "ok",
      text: "Fingerprinting finished: 12 albums checked, 2 skipped.",
    });
    expect(fingerprintStatusLine(true, pool({ status: "done", completed: 1 }))?.text).toBe(
      "Fingerprinting finished: 1 album checked.",
    );
  });

  it("with a key: stopped, and unavailable with its reason", () => {
    expect(fingerprintStatusLine(true, pool({ status: "cancelled", total: 9, completed: 3 }))?.text).toBe(
      "Fingerprinting stopped before it finished (3 of 9). It starts again after the next scan.",
    );
    expect(fingerprintStatusLine(true, pool({ status: "unavailable", skip_reason: "no decoder" }))?.text).toBe(
      "Fingerprinting could not run: no decoder",
    );
  });

  it("with a key: idle says it has not started", () => {
    expect(fingerprintStatusLine(true, pool())?.text).toContain("has not started yet");
  });
});

describe("Settings: fingerprinting section", () => {
  function renderSettings(keySet: boolean, status: FingerprintPoolStatus, hash = "") {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
    qc.setQueryData(["config"], { library_dir: null, exists: false });
    qc.setQueryData(["jobs"], []);
    qc.setQueryData(["settings"], settings(keySet));
    qc.setQueryData(["fingerprint-pool-status"], status);
    return render(
      <QueryClientProvider client={qc}>
        <MemoryRouter initialEntries={[`/settings${hash}`]}>
          <SettingsPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );
  }

  it("no longer tells anyone to install anything, and shows the status line", () => {
    renderSettings(false, pool({ status: "done" }));
    expect(screen.queryByText(/chromaprint/i)).toBeNull();
    expect(screen.queryByText(/fpcalc/i)).toBeNull();
    expect(screen.getByText(/Nothing needs installing/)).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("No AcoustID key is set");
  });

  it("with a key, the status line follows the fingerprinting progress", () => {
    renderSettings(true, pool({ status: "running", total: 8, completed: 2 }));
    expect(screen.getByRole("status")).toHaveTextContent("Fingerprinting albums: 2 of 8.");
  });

  it("arriving from the link focuses the key field", () => {
    renderSettings(false, pool(), "#acoustid-key");
    expect(screen.getByLabelText("AcoustID API key")).toHaveFocus();
  });
});
