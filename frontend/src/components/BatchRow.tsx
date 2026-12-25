/** One album of a batch preview: its changes, each with a tick, and the cover
 *  it would get (spec 016). */
import { useId } from "react";

import { batchCoverUrl } from "@/lib/api";
import { counted } from "@/lib/researchWords";
import type { BatchChange, BatchMember } from "@/lib/types";

const TICK =
  "mt-0.5 shrink-0 accent-accent focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";

const CHANGE_NAME = { match: "record the match", cover: "add the cover" } as const;

function changeText(c: BatchChange): string {
  if (c.kind === "cover") return `Add this cover to ${counted(c.music_files, "music file")} and as cover.jpg`;
  return c.release_title
    ? `Record the catalog match “${c.release_title}” as your choice`
    : "Record the match found earlier for this album as your choice";
}

export default function BatchRow({
  batchId,
  member,
  onInclude,
}: {
  batchId: string;
  member: BatchMember;
  onInclude: (changes: string[], included: boolean) => void;
}) {
  const nameId = useId();
  const on = member.changes.filter((c) => c.included).length;
  const cover = member.changes.find((c) => c.kind === "cover");
  return (
    <li className="px-3 py-2 flex gap-3">
      <input
        type="checkbox"
        className={TICK}
        checked={on === member.changes.length}
        ref={(el) => {
          if (el) el.indeterminate = on > 0 && on < member.changes.length;
        }}
        onChange={() => onInclude(member.changes.map((c) => c.id), on !== member.changes.length)}
        aria-label={`Include ${member.title}`}
        aria-describedby={nameId}
      />
      <div className="min-w-0 flex-1">
        <p id={nameId} className="break-words">
          <span className="font-medium">{member.title}</span>
          {member.artist && <span className="text-fg-3"> — {member.artist}</span>}
        </p>
        <ul className="mt-1 space-y-1">
          {member.changes.map((c) => (
            <li key={c.id}>
              <label className="flex items-start gap-2">
                <input
                  type="checkbox"
                  className={TICK}
                  checked={c.included}
                  onChange={() => onInclude([c.id], !c.included)}
                  aria-label={`${member.title}: ${CHANGE_NAME[c.kind]}`}
                />
                <span className="min-w-0 break-words text-fg-2">{changeText(c)}</span>
              </label>
            </li>
          ))}
        </ul>
        {!member.editions_compared && <p className="text-xs text-fg-3">Other editions were not looked up.</p>}
        {!member.listed_in_review && <p className="text-xs text-fg-3">Not listed in Review.</p>}
      </div>
      {cover && (
        <img
          // Only rows near the view ask for their picture.
          loading="lazy"
          src={batchCoverUrl(batchId, member.album_id)}
          alt={`New cover for ${member.title}`}
          className="w-16 h-16 shrink-0 rounded border border-line object-cover bg-bg-3"
        />
      )}
    </li>
  );
}
