/** Assisted or Manual, kept by the server (spec 014). */
import { useId } from "react";

import { useCleanupMode, useSetCleanupMode } from "@/hooks/useCleanupMode";
import { errorText } from "@/lib/errors";
import { FOCUS_TARGET_ATTR } from "@/lib/settingsSections";
import type { CleanupMode } from "@/lib/types";

const MODES: { value: CleanupMode | "automatic"; label: string; help: string }[] = [
  {
    value: "assisted",
    label: "Assisted",
    help: "Musaic proposes changes and ticks the ones it trusts. Nothing is saved until you approve it.",
  },
  {
    value: "manual",
    label: "Manual",
    help: "Every preview opens with nothing ticked, and several albums are never changed at once.",
  },
  { value: "automatic", label: "Automatic", help: "Not available yet." },
];

export default function CleanupModePanel() {
  const mode = useCleanupMode();
  const save = useSetCleanupMode();
  const name = useId();
  return (
    <section className="border border-line rounded-md bg-panel-2 overflow-hidden mb-6">
      <fieldset className="px-4 py-3 space-y-2">
        <legend className="sr-only">Cleanup mode</legend>
        {MODES.map((m) => {
          const id = `${name}-${m.value}`;
          const unavailable = m.value === "automatic";
          return (
            <div key={m.value} className="flex items-start gap-2">
              <input
                id={id}
                type="radio"
                name={name}
                className="mt-1 accent-[var(--accent)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
                checked={mode === m.value}
                disabled={unavailable || save.isPending}
                aria-describedby={`${id}-help`}
                {...(mode === m.value ? { [FOCUS_TARGET_ATTR]: true } : {})}
                onChange={() => {
                  if (m.value !== "automatic") save.mutate(m.value);
                }}
              />
              <div className="min-w-0">
                <label htmlFor={id} className="block text-sm font-medium">
                  {m.label}
                </label>
                <p id={`${id}-help`} className="text-xs text-fg-3">
                  {m.help}
                </p>
              </div>
            </div>
          );
        })}
        {save.isError && (
          <p role="alert" className="text-sm text-err">
            The mode was not changed: {errorText(save.error, "Try again.")}
          </p>
        )}
      </fieldset>
    </section>
  );
}
