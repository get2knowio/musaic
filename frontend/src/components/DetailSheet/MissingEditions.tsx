/** A Missing album has no lookup; editions already held can still be read. */
import { useHeldEditions } from "@/hooks/useAlbumEditions";

export default function MissingEditions({ albumId, onCompare }: { albumId: string; onCompare: () => void }) {
  const held = useHeldEditions(albumId);
  if (!held.data?.editions.length) return null;
  return (
    <div className="px-4 py-3 border-b border-line">
      <button
        type="button"
        className="h-8 px-3 rounded border border-line bg-panel text-sm text-fg-2 hover:bg-bg-3 hover:text-fg transition"
        onClick={onCompare}
      >
        Compare editions
      </button>
    </div>
  );
}
