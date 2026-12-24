/**
 * One row per album action, saying what it writes and whether it leaves the
 * machine (contracts/action-effects.md).
 */
import { describe, expect, it } from "vitest";

import { ACTION_EFFECTS, type ActionId } from "@/lib/actionEffects";

const ROWS: [ActionId, readonly string[], boolean, string][] = [
  [
    "my-tags",
    ["folder-sidecar"],
    false,
    "My Tags are saved in Musaic and in a small file in the album's folder. Your music files are not changed.",
  ],
  [
    "artwork",
    ["embedded-cover", "cover-sidecar"],
    true,
    "The cover is embedded in every track and written as the album's cover file, replacing the one there.",
  ],
  [
    "analysis",
    ["tags"],
    false,
    "Tempo (BPM) and loudness (ReplayGain) are measured and written as tags into the album's tracks.",
  ],
  ["reveal", ["none"], false, "Opens the album's folder. Nothing is changed."],
  [
    "lookup",
    ["none"],
    true,
    "Contacts MusicBrainz to find this album. If you have set up matching by audio, it may also identify tracks by their audio. The match it finds is saved. No file is changed.",
  ],
  [
    "research-all",
    ["none"],
    true,
    "This asks your assistants about what Musaic could not settle. No file, tag, cover or stored match is changed. Each answer waits for your approval.",
  ],
  [
    "backup",
    ["none"],
    false,
    "A backup copies Musaic's records. It does not copy or change your music files.",
  ],
  [
    "look-up-editions",
    ["none"],
    true,
    "Looks up the editions of this album in MusicBrainz and their artwork in the Cover Art Archive. What it finds is kept until Musaic is closed. It does not save a match, and no file is changed.",
  ],
  [
    "remove-album",
    ["none"],
    false,
    "This removes Musaic's record of this one album. No other album is affected.",
  ],
];

const SOURCES = import.meta.glob(["../**/*.tsx", "../**/*.ts", "!../**/*.test.*", "!./actionEffects.ts"], {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

describe("action effects", () => {
  it("has exactly one row for every action", () => {
    expect(Object.keys(ACTION_EFFECTS).sort()).toEqual(ROWS.map((r) => r[0]).sort());
  });

  it.each(ROWS)("%s says what it does", (id, fileEffects, contactsNetwork, statement) => {
    const row = ACTION_EFFECTS[id];
    expect(row.action).toBe(id);
    expect(row.fileEffects).toEqual(fileEffects);
    expect(row.contactsNetwork).toBe(contactsNetwork);
    expect(row.statement).toBe(statement);
  });

  it("lists what removing an album loses and keeps (musaic-db remove_album_records)", () => {
    const row = ACTION_EFFECTS["remove-album"];
    expect(row.lostRecords).toEqual([
      "the album details shown in this panel",
      "its MusicBrainz match, and the matches you rejected for it",
      "its audio fingerprints",
      "Musaic's copy of the My Tags on its tracks",
    ]);
    expect(row.kept).toEqual([
      "Your music files and folders are not touched.",
      "Findings and research history recorded for this album stay in Musaic's records.",
    ]);
    expect(row.ifItReturns).toBe(
      "If the folder comes back, the next scan adds it as a new album, without its previous match and fingerprints. Its My Tags come back if the small file that holds them is still in the folder.",
    );
  });

  it("is the only place a statement is written", () => {
    expect(Object.keys(SOURCES).length).toBeGreaterThan(20);
    for (const [, , , statement] of ROWS) {
      const firstSentence = statement.split(". ")[0];
      for (const [file, text] of Object.entries(SOURCES)) {
        expect(text.replace(/\s+/g, " "), file).not.toContain(firstSentence);
      }
    }
  });
});
