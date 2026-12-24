/**
 * What an album action writes and whether it leaves the machine: the sentence
 * shown beside the action
 * (specs/009-music-folder-browse/contracts/action-effects.md). Shaped like
 * `fixConsequences.ts`. The behaviour described is the backend's; change the
 * sentence with the code.
 */
import type { FileEffect } from "./fixConsequences";

export type ActionId =
  | "my-tags"
  | "artwork"
  | "analysis"
  | "reveal"
  | "lookup"
  | "look-up-editions"
  | "backup"
  | "remove-album"
  | "research-all";

export interface ActionEffect {
  action: ActionId;
  /** Every kind of change to music files or the album folder. */
  fileEffects: readonly FileEffect[];
  /** The action can send a request outside the machine. */
  contactsNetwork: boolean;
  statement: string;
  /** `remove-album`: the records removed, in the words shown. */
  lostRecords?: readonly string[];
  /** `remove-album`: what is not touched. */
  kept?: readonly string[];
  /** `remove-album`: what a scan does if the folder comes back. */
  ifItReturns?: string;
}

const row = (
  action: ActionId,
  fileEffects: readonly FileEffect[],
  contactsNetwork: boolean,
  statement: string,
  more: Pick<ActionEffect, "lostRecords" | "kept" | "ifItReturns"> = {},
): ActionEffect => ({ action, fileEffects, contactsNetwork, statement, ...more });

export const ACTION_EFFECTS: Readonly<Record<ActionId, ActionEffect>> = {
  "my-tags": row(
    "my-tags",
    ["folder-sidecar"],
    false,
    "My Tags are saved in Musaic and in a small file in the album's folder. Your music files are not changed.",
  ),
  // Contacts a server only when the cover is fetched from an address given.
  artwork: row(
    "artwork",
    ["embedded-cover", "cover-sidecar"],
    true,
    "The cover is embedded in every track and written as the album's cover file, replacing the one there.",
  ),
  analysis: row(
    "analysis",
    ["tags"],
    false,
    "Tempo (BPM) and loudness (ReplayGain) are measured and written as tags into the album's tracks.",
  ),
  reveal: row("reveal", ["none"], false, "Opens the album's folder. Nothing is changed."),
  lookup: row(
    "lookup",
    ["none"],
    true,
    "Contacts MusicBrainz to find this album. If you have set up matching by audio, it may also identify tracks by their audio. The match it finds is saved. No file is changed.",
  ),
  // Stores nothing: the editions are held in memory (musaic-services/src/editions.rs).
  "look-up-editions": row(
    "look-up-editions",
    ["none"],
    true,
    "Looks up the editions of this album in MusicBrainz and their artwork in the Cover Art Archive. What it finds is kept until Musaic is closed. It does not save a match, and no file is changed.",
  ),
  backup: row(
    "backup",
    ["none"],
    false,
    "A backup copies Musaic's records. It does not copy or change your music files.",
  ),
  // Queues requests only; what leaves the machine is what an assistant takes.
  "research-all": row(
    "research-all",
    ["none"],
    true,
    "This asks your assistants about what Musaic could not settle. No file, tag, cover or stored match is changed. Each answer waits for your approval.",
  ),
  // The lists are what musaic-db/tests/remove_album_records.rs shows; the
  // return is what musaic-app/tests/ops_library.rs shows.
  "remove-album": row(
    "remove-album",
    ["none"],
    false,
    "This removes Musaic's record of this one album. No other album is affected.",
    {
      lostRecords: [
        "the album details shown in this panel",
        "its MusicBrainz match, and the matches you rejected for it",
        "its audio fingerprints",
        "Musaic's copy of the My Tags on its tracks",
      ],
      kept: [
        "Your music files and folders are not touched.",
        "Findings and research history recorded for this album stay in Musaic's records.",
      ],
      ifItReturns:
        "If the folder comes back, the next scan adds it as a new album, without its previous match and fingerprints. Its My Tags come back if the small file that holds them is still in the folder.",
    },
  ),
};
