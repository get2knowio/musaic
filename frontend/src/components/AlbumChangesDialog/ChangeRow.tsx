/**
 * One change: what it is, old and new, where the new value comes from, what it
 * touches, and a tick when it can be left out.
 */
import { useId } from "react";

import ChangedName from "@/components/ChangedName";
import EditionArt from "./EditionArt";
import { changeName, changeReasonText, CERTAINTY, EFFECT, INSEPARABLE, MARK, SOURCE } from "@/lib/editionWords";
import type { PlanChange } from "@/lib/types";

const sentenceCase = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

function Values({ change }: { change: PlanChange }) {
  if (change.old === null && change.new === null) return null;
  // A match names a catalog id: said, not shown.
  if (change.kind === "match") {
    if (change.old !== null && change.old === change.new) {
      return <p className="text-xs">Keeps the saved match as your choice, so no later lookup replaces it.</p>;
    }
    return <p className="text-xs">{change.old ? "Saves this edition's work in place of the saved match." : "Saves the catalog match."}</p>;
  }
  const rename = change.kind === "file";
  return (
    <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-2 text-xs">
      <dt className="text-fg-4">Now</dt>
      <dd className="break-words">
        {rename && change.old !== null && change.new !== null ? (
          <ChangedName oldName={change.old} newName={change.new} side="old" />
        ) : (
          (change.old ?? "Nothing")
        )}
      </dd>
      <dt className="text-fg-4">New</dt>
      <dd className="break-words">
        {rename && change.old !== null && change.new !== null ? (
          <ChangedName oldName={change.old} newName={change.new} side="new" />
        ) : (
          (change.new ?? "Nothing")
        )}
      </dd>
    </dl>
  );
}

/** The files a change touches. A long run of tag writes is folded, so one
 *  album-wide change does not push the others out of sight. */
function Effects({ effects }: { effects: PlanChange["effects"] }) {
  if (effects.length === 0) return null;
  const fold = effects.filter((e) => e.what === "tags").length > 3;
  const lines = (of: PlanChange["effects"]) => (
    <ul>
      {of.map((e, i) => (
        <li key={i} className="break-all">
          {EFFECT[e.what](e.before, e.after)}
        </li>
      ))}
    </ul>
  );
  const tags = effects.filter((e) => e.what === "tags");
  return (
    <div className="text-xs text-fg-3">
      {fold ? (
        <>
          <details>
            <summary className="cursor-pointer">Writes tags in {tags.length} files</summary>
            {lines(tags)}
          </details>
          {lines(effects.filter((e) => e.what !== "tags"))}
        </>
      ) : (
        lines(effects)
      )}
    </div>
  );
}

export default function ChangeRow({
  change,
  albumId,
  outstanding,
  ticked,
  disabled,
  onToggle,
}: {
  change: PlanChange;
  albumId: string;
  /** What is left of an earlier save. */
  outstanding?: boolean;
  ticked: boolean;
  disabled: boolean;
  onToggle: (ticked: boolean) => void;
}) {
  const id = useId();
  const name = sentenceCase(changeName(change));
  const tickable = change.group === "verified";
  const cover = change.cover;
  return (
    <li className="px-3 py-2 border-b border-line last:border-b-0">
      <div className="flex items-start gap-2">
        {tickable && (
          <input
            id={id}
            type="checkbox"
            className="mt-1 accent-[var(--accent)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
            checked={ticked}
            disabled={disabled}
            onChange={(e) => onToggle(e.target.checked)}
          />
        )}
        <div className="min-w-0 flex-1 space-y-0.5">
          {tickable ? (
            <label htmlFor={id} className="block font-medium text-sm break-words">
              {name}
            </label>
          ) : (
            <p className="font-medium text-sm break-words">{name}</p>
          )}
          {change.marks.length > 0 && <p className="text-xs text-warn">{change.marks.map((m) => MARK[m]).join(" · ")}</p>}
          {change.reason && <p className="text-sm">{changeReasonText(change.reason)}</p>}
          <Values change={change} />
          {change.files.length > 0 && (
            <details className="text-xs text-fg-3">
              <summary className="cursor-pointer">
                Old value in each of {change.files.length} {change.files.length === 1 ? "file" : "files"}
              </summary>
              <ul>
                {change.files.map((f) => (
                  <li key={f.file} className="break-all">
                    {f.file}: {f.old ?? "Nothing"}
                  </li>
                ))}
              </ul>
            </details>
          )}
          {cover && (
            <div className="text-xs text-fg-3">
              <p>
                Now: {cover.embedded ? "artwork in the files" : "no artwork in the files"}
                {cover.sidecars.length > 0 ? `, ${cover.sidecars.join(", ")}` : ""}
              </p>
              {/* A save's own image is kept with its record and has no preview. */}
              {cover.new &&
                (outstanding ? (
                  <p>The artwork you approved earlier.</p>
                ) : (
                  <EditionArt albumId={albumId} reference={cover.new.ref} alt="The new artwork" />
                ))}
            </div>
          )}
          <Effects effects={change.effects} />
          {change.inseparable && <p className="text-xs text-fg-3">{INSEPARABLE[change.inseparable] ?? change.inseparable}</p>}
          <p className="text-xs text-fg-4">
            {outstanding ? "From your earlier approval" : `From ${SOURCE[change.source]} · ${CERTAINTY[change.certainty]}`}
          </p>
        </div>
      </div>
    </li>
  );
}
