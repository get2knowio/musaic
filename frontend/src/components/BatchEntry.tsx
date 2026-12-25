/**
 * Review's way into a batch (spec 016): one press for the widest scope on
 * offer, and a menu that names each scope with its number. Nothing here saves
 * or writes: it opens the preview.
 */
import { useRef } from "react";
import * as DropdownMenu from "@radix-ui/react-dropdown-menu";
import { ChevronDown, ListChecks } from "lucide-react";

import type { BatchOption } from "@/lib/albumBatch";

const BUTTON =
  "h-7 min-h-7 border border-line text-xs text-fg-2 hover:bg-bg-3 transition inline-flex items-center gap-1.5 " +
  "disabled:opacity-60 focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";

export default function BatchEntry({
  available,
  options,
  onOpen,
}: {
  /** Whether any scope has something to prepare. */
  available: boolean;
  /** The scopes on offer now: read when asked, as "on screen" moves. */
  options: () => BatchOption[];
  onOpen: (options: BatchOption[], initial: BatchOption["key"]) => void;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const chosen = useRef<{ options: BatchOption[]; initial: BatchOption["key"] } | null>(null);
  const press = () => {
    const now = options();
    if (now[0]) onOpen(now, now[0].key);
  };
  return (
    <div className="inline-flex">
      <button type="button" className={`${BUTTON} rounded-l px-2.5`} disabled={!available} onClick={press}>
        <ListChecks className="w-3 h-3 shrink-0" aria-hidden />
        Preview batch
      </button>
      <DropdownMenu.Root>
        <DropdownMenu.Trigger asChild>
          <button
            ref={trigger}
            type="button"
            className={`${BUTTON} rounded-r border-l-0 px-1.5`}
            disabled={!available}
            aria-label="Choose what to preview"
          >
            <ChevronDown className="w-3 h-3" aria-hidden />
          </button>
        </DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <Items
            options={options}
            onChoose={(all, initial) => (chosen.current = { options: all, initial })}
            onClosed={(e) => {
              const pick = chosen.current;
              chosen.current = null;
              if (!pick) return;
              // The dialog gives focus back to what had it: this button, not
              // an item of a menu that is gone.
              e.preventDefault();
              trigger.current?.focus();
              onOpen(pick.options, pick.initial);
            }}
          />
        </DropdownMenu.Portal>
      </DropdownMenu.Root>
    </div>
  );
}

function Items({
  options,
  onChoose,
  onClosed,
}: {
  options: () => BatchOption[];
  onChoose: (options: BatchOption[], initial: BatchOption["key"]) => void;
  onClosed: (e: Event) => void;
}) {
  // Mounted while the menu is open, so read for this opening.
  const now = options();
  return (
    <DropdownMenu.Content
      align="end"
      sideOffset={4}
      onCloseAutoFocus={onClosed}
      className="z-50 max-w-[90vw] rounded-md border border-line bg-panel shadow-popup p-1 text-sm"
    >
      {now.map((o) => (
        <DropdownMenu.Item
          key={o.key}
          onSelect={() => onChoose(now, o.key)}
          className="px-2 py-1.5 rounded-sm cursor-pointer outline-none data-[highlighted]:bg-bg-3"
        >
          {o.name}
        </DropdownMenu.Item>
      ))}
    </DropdownMenu.Content>
  );
}
