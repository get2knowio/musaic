/**
 * Exactly what choosing one edition would change, in three groups. There is no
 * control here that writes.
 */
import { useId } from "react";

import ChangeRow from "./ChangeRow";
import { editionLabel } from "./style";
import { removedSentence, type Ticks } from "@/lib/editionPlan";
import { GROUP } from "@/lib/editionWords";
import type { ChangeGroup, ChangePlan, Edition } from "@/lib/types";

const GROUPS: ChangeGroup[] = ["verified", "conflict", "excluded"];

export default function Preview({
  editions,
  release,
  plan,
  missing,
  ticks,
  manual,
  disabled,
  onRelease,
  onToggle,
}: {
  editions: readonly Edition[];
  release: string;
  /** `null` while the changes for this edition are being worked out. */
  plan: ChangePlan | null;
  missing: boolean;
  ticks: Ticks;
  /** `ticks` holds what is wanted, not what is not. */
  manual: boolean;
  disabled: boolean;
  onRelease: (releaseId: string) => void;
  onToggle: (id: string, ticked: boolean) => void;
}) {
  const id = useId();
  const select = useId();
  return (
    <div className="space-y-3">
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
      <p className="text-sm text-fg-2">
        Nothing has been written. To make a change, leave this and use the album's own actions.
      </p>
      {missing ? (
        <p className="text-sm">The album's folder is not there, so no changes are offered.</p>
      ) : !plan ? (
        <p className="text-sm text-fg-3">Working out the changes…</p>
      ) : (
        <>
          {plan.removed.length > 0 && (
            <ul className="text-sm text-fg-2" aria-label="Removed with your change">
              {removedSentence(plan.removed, plan.changes).map((s) => (
                <li key={s}>{s}</li>
              ))}
            </ul>
          )}
          {plan.changes.length === 0 && <p className="text-sm">This edition would change nothing.</p>}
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
                      ticked={manual ? ticks.has(c.id) : !ticks.has(c.id)}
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
