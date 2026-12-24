/** Shared by the parts of the comparison. */
import type { Edition } from "@/lib/types";

export const BUTTON =
  "h-8 px-3 rounded border border-line bg-panel text-sm text-fg-2 hover:bg-bg-3 hover:text-fg transition inline-flex items-center gap-1.5 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent disabled:opacity-60 aria-disabled:opacity-60";

export const editionLabel = (e: Edition) =>
  [e.date ?? "Date unknown", e.country, e.format, e.catalog_numbers[0]].filter(Boolean).join(" · ");
