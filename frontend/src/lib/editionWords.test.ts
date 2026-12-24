/** Every code the server sends has a sentence, in a collector's words. */
import { describe, expect, it } from "vitest";

import * as words from "@/lib/editionWords";

describe("edition words", () => {
  it("has a sentence for every code", () => {
    for (const table of [
      words.READING,
      words.UNKNOWN_ATTRIBUTE,
      words.MARK,
      words.SOURCE,
      words.CERTAINTY,
      words.GROUP,
    ]) {
      for (const text of Object.values(table)) expect(text.length).toBeGreaterThan(0);
    }
  });

  it("puts counts into the reasons, singular and plural", () => {
    expect(words.reasonText({ code: "files_unpaired", count: 1 })).toBe("1 file is not on this edition.");
    expect(words.reasonText({ code: "files_unpaired", count: 2 })).toBe("2 files are not on this edition.");
    expect(words.reasonText({ code: "missing_from_end", count: 2 })).toBe(
      "2 tracks are missing from the end, as a bonus or a second pressing would be.",
    );
    expect(words.reasonText({ code: "album_missing", count: null })).toBe("The album's folder is not there.");
  });

  it("says why a change is set aside, naming what it collides with", () => {
    expect(words.changeReasonText({ code: "rename_collision", with: "01 - A.flac", detail: null })).toBe(
      "Another file already has the new name: 01 - A.flac.",
    );
    expect(words.changeReasonText({ code: "art_unavailable", with: null, detail: "offline" })).toBe(
      "The artwork is not available: offline.",
    );
    expect(words.changeReasonText({ code: "art_unavailable", with: null, detail: "not_asked" })).toBe(
      "The artwork is not available: it has not been looked up.",
    );
    expect(words.changeReasonText({ code: "not_requested", with: "files", detail: null })).toBe(
      "It needs a kind of change that was not asked for: file names.",
    );
  });

  it("names a change as a collector would", () => {
    expect(words.changeName({ kind: "tag", field: "album_artist", file: null })).toBe("album artist tag");
    expect(words.changeName({ kind: "tag", field: "title", file: "01.flac" })).toBe("title tag of 01.flac");
    expect(words.changeName({ kind: "tag", field: "title", file: null })).toBe("album title tag");
    expect(words.changeName({ kind: "cover", field: null, file: null })).toBe("artwork");
    expect(words.changeName({ kind: "match", field: null, file: null })).toBe("catalog match");
    expect(words.changeName({ kind: "file", field: "folder", file: null })).toBe("folder name");
    expect(words.changeName({ kind: "file", field: null, file: "09.flac" })).toBe("file 09.flac");
  });
});
