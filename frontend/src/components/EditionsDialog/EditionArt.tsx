/** The image of a held edition or a staged candidate, never fetched from
 *  outside: the page may only show same-origin and `data:` images. */
import { useQuery } from "@tanstack/react-query";

import { editionArtUrl } from "@/lib/api";
import { fetchCoverPreview } from "@/lib/coverPreview";

export default function EditionArt({ albumId, reference, alt }: { albumId: string; reference: string; alt: string }) {
  const art = useQuery({
    queryKey: ["album-editions-art", albumId, reference],
    queryFn: ({ signal }) => fetchCoverPreview(editionArtUrl(albumId, reference), signal),
    // The image behind a held edition or a staged token never changes.
    staleTime: Infinity,
    gcTime: 0,
  });
  if (art.data?.status === "ok") {
    return <img src={art.data.dataUrl} alt={alt} className="w-20 h-20 object-contain rounded border border-line" />;
  }
  return (
    <span role="img" aria-label={alt} className="text-xs text-fg-3">
      {art.isPending ? "Loading artwork…" : "Artwork can't be shown"}
    </span>
  );
}
