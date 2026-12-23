/**
 * The navigation's Review number is the snapshot's albums (spec 011): one
 * per album, not per finding.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

import Sidebar from "@/components/Sidebar";
import type { ReviewSnapshot } from "@/lib/reviewSnapshot";
import { elevenFindings, snapshot } from "@/test/reviewSnapshot";

afterEach(() => vi.unstubAllGlobals());

const request = { id: "p1", title: "A", albumId: null, expiresAt: "2030-01-01T00:00:00Z" };

function renderWith(held: ReviewSnapshot | null) {
  vi.stubGlobal("fetch", vi.fn(async () => new Response("{}", { status: 500 })));
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["jobs"], []);
  qc.setQueryData(["albums-snapshot"], []);
  if (held) qc.setQueryData(["review"], held);
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <Sidebar />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  const link = screen.getByRole("link", { name: /Review/ });
  const badge = () => link.querySelector("[data-badge]")?.firstChild?.textContent ?? null;
  return { link, badge };
}

describe("Review's number", () => {
  it("five albums with eleven findings say 5, named in albums", () => {
    const { link, badge } = renderWith(elevenFindings());
    expect(badge()).toBe("5");
    expect(link).toHaveAccessibleName(/^Review\s*5\s*albums$/);
  });

  it("shows that something waits when there is only a permission request", () => {
    const { link, badge } = renderWith(snapshot({ requests: [request] }));
    expect(badge()).toBe("1");
    expect(link).toHaveAccessibleName(/^Review\s*1\s*request$/);
  });

  it("marks an incomplete count as a lower bound", () => {
    const { badge } = renderWith({ ...elevenFindings(), incomplete: ["findings"] });
    expect(badge()).toBe("5+");
  });

  it("is ? when nothing is known", async () => {
    const unknown = renderWith(null);
    await waitFor(() => expect(unknown.badge()).toBe("?"));
  });

  it("shows nothing at a complete zero", () => {
    expect(renderWith(snapshot()).badge()).toBeNull();
  });
});
