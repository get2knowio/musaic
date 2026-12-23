/**
 * Focus hand-offs between an album list (tiles or rows) and the album panel
 * docked beside it.
 *
 *  - Opening an album from the keyboard moves focus to the panel heading;
 *    a mouse click leaves focus where it is. The list asks with
 *    `requestPanelFocus(id)`; the panel showing `id` takes the request.
 *  - Closing returns focus to the album's tile; to the list region
 *    (`data-library-list`) when the tile is not rendered (filtered out,
 *    removed); and to `<main>` when there is no list (another page).
 */

let pending: string | null = null;
const subscribers = new Set<(albumId: string) => void>();

/** Ask the panel to focus its heading once it shows `albumId`. */
export function requestPanelFocus(albumId: string): void {
  pending = albumId;
  for (const s of subscribers) s(albumId);
}

/** True when a focus request for `albumId` is waiting; clears any request. */
export function takePanelFocusRequest(albumId: string): boolean {
  const hit = pending === albumId;
  pending = null;
  return hit;
}

/** Be told of requests, e.g. for the album the panel already shows. */
export function subscribePanelFocus(cb: (albumId: string) => void): () => void {
  subscribers.add(cb);
  return () => {
    subscribers.delete(cb);
  };
}

// ---------- the album list ----------

export interface RevealOptions {
  /** Focus the album's link once it is drawn. */
  focus?: boolean;
  /** `nearest` (the default) leaves an entry that is fully in view alone. */
  align?: "nearest" | "start";
}

/** What the mounted list (`components/VirtualAlbums.tsx`) answers. The list
 *  draws only part of the results, so an album is looked up there, never in
 *  the page. */
export interface AlbumListHandle {
  reveal(albumId: string, options?: RevealOptions): "shown" | "absent";
  firstInView(): string | null;
}

let albumList: AlbumListHandle | null = null;

export function registerAlbumList(handle: AlbumListHandle): () => void {
  albumList = handle;
  return () => {
    if (albumList === handle) albumList = null;
  };
}

/** Draw the album's entry and bring it into view; `absent` when it is not in
 *  the results. */
export function revealAlbum(albumId: string, options?: RevealOptions): "shown" | "absent" {
  return albumList?.reveal(albumId, options) ?? "absent";
}

export function firstAlbumInView(): string | null {
  return albumList?.firstInView() ?? null;
}

/** Focus `<main>`, making it programmatically focusable if needed. */
export function focusMain(): void {
  const main = document.querySelector<HTMLElement>("main");
  if (!main) return;
  if (!main.hasAttribute("tabindex")) main.setAttribute("tabindex", "-1");
  main.focus({ preventScroll: true });
}

/** Focus the list itself, e.g. when the open album's tile is about to go. */
export function focusAlbumListOrMain(): void {
  const list = document.querySelector<HTMLElement>("[data-library-list]");
  if (list) list.focus({ preventScroll: true });
  else focusMain();
}

/** Focus the album's entry, revealed first; else the list, else `<main>`. */
export function focusAlbumEntry(albumId: string): void {
  if (revealAlbum(albumId, { focus: true }) === "absent") focusAlbumListOrMain();
}
