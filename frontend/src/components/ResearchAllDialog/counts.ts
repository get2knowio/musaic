import { counted } from "@/lib/researchWords";
import type { ResearchAllPreview, ResearchAllRow, ResearchQuestionKind } from "@/lib/types";

/** The preview's numbers without the albums taken out of it. */
export function countsWithout(preview: ResearchAllPreview, removed: ReadonlyMap<string, ResearchAllRow>) {
  const kinds: Record<ResearchQuestionKind, number> = { ...preview.questions };
  let already = preview.already_requested;
  for (const row of removed.values()) {
    for (const q of row.questions) {
      kinds[q.kind] -= 1;
      if (q.already_requested) already -= 1;
    }
  }
  const albums = preview.albums - removed.size;
  const questions = kinds.identification + kinds.metadata + kinds.artwork;
  return {
    albums,
    questions,
    kinds,
    already,
    toSend: questions - already,
    // The Send button counts `toSend`, so a different number here is explained.
    text:
      `${counted(albums, "album")}, ${counted(questions, "request")}` +
      (already > 0 ? `, ${already} of them already requested` : ""),
  };
}

/** A hint's limit counts characters (code points), as the server does. */
export const hintLength = (hint: string) => [...hint].length;
