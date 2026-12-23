/**
 * A large collection for the Library list's tests, in the order and with the
 * names of the benchmark's generated one (scripts/bench/gen_bench_library.py).
 */
import type { Album } from "@/lib/types";
import { makeAlbum } from "./fixtures";

export const albumId = (n: number) => `a${String(n).padStart(5, "0")}`;

export function makeAlbums(count: number): Album[] {
  return Array.from({ length: count }, (_, i) => {
    const n = i + 1;
    const artist = `Artist ${String(Math.ceil(n / 25)).padStart(3, "0")}`;
    const title = `Album ${String(n).padStart(5, "0")}`;
    return makeAlbum({
      id: albumId(n),
      path: `/music/${artist} - ${title} [FLAC]`,
      dir_name: `${artist} - ${title} [FLAC]`,
      dir_artist: artist,
      dir_album: title,
      artist,
      album_artist: artist,
      title,
      year: String(1970 + (n % 50)),
      track_count: 1,
    });
  });
}
