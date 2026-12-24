/**
 * An analysis that rewrites a FLAC reports what it could not keep of the old
 * file (`warnings` on `file_done`, and on `album_done` for the ReplayGain
 * album pass). The stream collects them as "filename: text" and the detail
 * sheet lists them.
 */
import { describe, it, expect, vi, beforeEach } from "vitest";
import { act, render, renderHook, screen } from "@testing-library/react";

vi.mock("@/lib/sse", () => ({ postSse: vi.fn() }));

import { postSse } from "@/lib/sse";
import { useAnalyzeStream } from "@/hooks/useAnalyzeStream";
import RewriteWarnings from "@/components/DetailSheet/RewriteWarnings";

type Handlers = Record<string, (data: unknown) => void>;

/** postSse that replays `frames` through the hook's handlers. */
function replay(frames: [string, unknown][]) {
  vi.mocked(postSse).mockImplementation(async (_url, _body, events: Handlers) => {
    for (const [name, data] of frames) events[name]?.(data);
  });
}

const LINK = "This file had 1 other hard link.";

beforeEach(() => {
  vi.mocked(postSse).mockReset();
});

describe("rewrite warnings", () => {
  it("analysis collects file_done and album_done warnings", async () => {
    replay([
      ["start", { what: "replaygain", file_count: 1 }],
      ["file_started", { index: 0, filename: "01 - One.flac" }],
      ["file_done", { index: 0, filename: "01 - One.flac", replaygain_track_gain: "-1.00 dB", warnings: [LINK] }],
      ["album_done", { replaygain_album_gain: "-1.00 dB", replaygain_album_peak: "0.5", warnings: [`01 - One.flac: ${LINK}`] }],
      ["done", { what: "replaygain", analyzed_count: 1, errors: 0 }],
    ]);
    const { result } = renderHook(() => useAnalyzeStream());
    await act(() => result.current.start("abc", "replaygain"));
    expect(result.current.state.status).toBe("done");
    expect(result.current.state.warnings).toEqual([
      `01 - One.flac: ${LINK}`,
      `01 - One.flac: ${LINK}`,
    ]);
  });

  it("lists each warning, and nothing when there are none", () => {
    const { container, rerender } = render(<RewriteWarnings warnings={[]} />);
    expect(container).toBeEmptyDOMElement();
    rerender(<RewriteWarnings warnings={[`01 - One.flac: ${LINK}`]} />);
    expect(screen.getByText(/1 warning: file attributes not kept/)).toBeInTheDocument();
    expect(screen.getByText(`01 - One.flac: ${LINK}`)).toBeInTheDocument();
  });
});
