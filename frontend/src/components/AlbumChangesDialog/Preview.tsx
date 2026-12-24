/**
 * Exactly what saving would change, in three groups. Nothing is written by
 * looking: approving is the dialog's own control.
 */
import { useId } from "react";

import ChangeRow from "./ChangeRow";
import { editionLabel } from "./style";
import { removedSentence } from "@/lib/editionPlan";
import { GROUP } from "@/lib/editionWords";
import type { ChangeGroup, ChangePlan, Edition } from "@/lib/types";

const GROUPS: ChangeGroup[] = ["verified", "conflict", "excluded"];

export default function Preview({
  editions,
  release,
  plan,
  missing,
  needsLookup,
  outstanding,
  isTicked,
  disabled,
  onRelease,
  onToggle,
}: {
  editions: readonly Edition[];
  /** `null` for a source that is not an edition. */
  release: string | null;
  /** `null` while the changes for this edition are being worked out. */
  plan: ChangePlan | null;
  missing: boolean;
  /** The changes wait for the stored match to be looked up. */
  needsLookup?: boolean;
  outstanding?: boolean;
  isTicked: (id: string) => boolean;
  disabled: boolean;
  onRelease: (releaseId: string) => void;
  onToggle: (id: string, ticked: boolean) => void;
}) {
  const id = useId();
  const select = useId();
  return (
    <div className="space-y-3">
      {release !== null && (
        <div className="flex flex-wrap items-center gap-2">
          <label htmlFor={select} className="text-sm text-fg-3">
            Edition
          </label>
          <select
            id={select}
            className="h-8 max-w-full min-w-0 rounded border border-line bg-panel text-sm px-2"
            value={release}
            onChange={(e) => onRelease(e.target.value)}
          >
            {editions.map((e) => (
              <option key={e.release_id} value={e.release_id}>
                {editionLabel(e)}
              </option>
            ))}
          </select>
        </div>
      )}
      <p className="text-sm text-fg-2">Nothing has been written. Only what is ticked is saved when you approve.</p>
      {missing ? (
        <p className="text-sm">The album's folder is not there, so no changes are offered.</p>
      ) : !plan ? (
        // Said above, with the button that does it.
        !needsLookup && <p className="text-sm text-fg-3">Working out the changes…</p>
      ) : (
        <>
          {plan.removed.length > 0 && (
            <ul className="text-sm text-fg-2" aria-label="Removed with your change">
              {removedSentence(plan.removed, plan.changes).map((s) => (
                <li key={s}>{s}</li>
              ))}
            </ul>
          )}
          {plan.changes.length === 0 && <p className="text-sm">There is nothing to change.</p>}
          {GROUPS.map((group) => {
            const rows = plan.changes.filter((c) => c.group === group);
            if (rows.length === 0) return null;
            return (
              <section key={group} aria-labelledby={`${id}-${group}`}>
                <h3 id={`${id}-${group}`} className="text-sm font-semibold mb-1">
                  {GROUP[group]}
                </h3>
                <ul className="border border-line rounded-md bg-panel-2">
                  {rows.map((c) => (
                    <ChangeRow
                      key={c.id}
                      change={c}
                      albumId={plan.album_id}
                      outstanding={outstanding}
                      ticked={isTicked(c.id)}
                      disabled={disabled}
                      onToggle={(t) => onToggle(c.id, t)}
                    />
                  ))}
                </ul>
              </section>
            );
          })}
        </>
      )}
    </div>
  );
}
