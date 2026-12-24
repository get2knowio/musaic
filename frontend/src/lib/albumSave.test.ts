import { describe, expect, it } from "vitest";

import { announcement, changeResults, isResolved, newRequestKey, staleText } from "@/lib/albumSave";
import { save, step } from "@/test/editions";

describe("the wording of a save", () => {
  it("gives one line per change and group, combining the files", () => {
    const lines = changeResults([
      step("s1", { file: "1.flac", outcome: "confirmed" }),
      step("s2", { file: "2.flac", outcome: "failed", reason: "file_changed" }),
      step("s3", { group: "beside", file: "folder.jpg", change_ids: ["c"], summary: { field: "cover", old: null, new: null }, outcome: "skipped", reason: "offline" }),
      step("s4", { group: "beside", file: "cover.jpg", change_ids: ["c"], summary: { field: "cover", old: null, new: null }, outcome: "failed", reason: "offline" }),
      step("s5", { group: "beside", file: ".musaic.json", change_ids: ["n"], summary: { field: "tracknumber", old: null, new: null } }),
    ]);
    expect(lines.map((l) => [l.name, l.result])).toEqual([
      ["Title in 2 files", "Saved in 1. Not saved: the file changed in 1."],
      ["Remove folder.jpg", "Skipped: Musaic is offline"],
      ["cover.jpg", "Not saved: Musaic is offline"],
      ["My Tags file", "Waiting"],
    ]);
  });

  it("is resolved when fully saved, or ended and dismissed", () => {
    expect(isResolved(save("confirmed"))).toBe(true);
    expect(isResolved(save("partly_saved"))).toBe(false);
    expect(isResolved(save("partly_saved", [], { dismissed: true }))).toBe(true);
    expect(isResolved(save("unfinished"))).toBe(false);
  });

  it("names what changed since the preview", () => {
    expect(staleText(["library"])).toBe("the library was switched or restored");
    expect(staleText(["files", "evidence", "selection"])).toBe(
      "a file changed, the edition or match it was worked out from changed and the selected values changed",
    );
  });

  it("announces each state in one sentence", () => {
    expect(announcement(save("unfinished"))).toBe("This save did not finish.");
    expect(announcement(save("failed"))).toBe("Not saved: none of the approved changes was saved.");
  });

  it("makes keys the server takes", () => {
    const a = newRequestKey();
    expect(a).toMatch(/^[A-Za-z0-9_-]{8,128}$/);
    expect(newRequestKey()).not.toBe(a);
  });
});
