/**
 * The Library list's window: of all the results only the entries around the
 * view are in the page, with padding standing in for the rest, so the
 * browser's own scrollbar spans the whole collection. The focused entry stays
 * drawn wherever it is. It also keeps one's place (which album is held on to
 * while the layout or the results change, and the position remembered per
 * view) and travels the list by keyboard. Contracts in
 * specs/010-virtualized-album-list/contracts/.
 */
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type FocusEvent,
  type KeyboardEvent,
  type ReactNode,
} from "react";

import { registerAlbumList, type AlbumListHandle } from "@/components/DetailSheet/panelFocus";
import { readGeometry, sameGeometry, UNMEASURED, windowSize } from "@/lib/listGeometry";
import {
  applyMarker,
  chooseMarker,
  formatPosition,
  parsePosition,
  type Marker,
  type Position,
} from "@/lib/placeMarker";
import type { Album } from "@/lib/types";
import {
  clampScroll,
  drawnRange,
  FIRST_ROWS,
  pageRows,
  revealOffset,
  rowPitch,
  totalHeight,
  UNRESOLVED_COLUMNS,
  type Geometry,
  type ViewKind,
} from "@/lib/virtualRange";

/** What the page tells the list about keeping its place. */
export interface PlaceProps {
  /** Where the view's position is remembered (`sessionStorage`). */
  storageKey: string;
  /** The list is loaded and no scan is adding to it. */
  complete: boolean;
  /** Whether the page shows an album opened from elsewhere. Asked at each
   *  write: the visit is noted only after this has rendered. */
  isDetour: () => boolean;
  /** Names the search, collection and sort shown. A position left in other
   *  results says nothing about these. */
  results: string;
  /** Counts the collector's own changes of search, collection and sort. */
  epoch: number;
  /** Tell the page which `epoch` this list shows; true when it differs from
   *  the one the last list showed, so the collector changed something. */
  noteEpoch: (epoch: number) => boolean;
}

interface Props {
  view: ViewKind;
  albums: Album[];
  /** Scan placeholders after the albums. */
  placeholders: number;
  /** 1 in rows view; the collector's tile column count, or null. */
  fixedColumns: number | null;
  openId: string | null;
  place?: PlaceProps;
  className?: string;
  style?: CSSProperties;
  itemClassName?: (index: number, total: number) => string;
  renderAlbum: (album: Album) => ReactNode;
  renderPlaceholder: (index: number) => ReactNode;
}

/** What the last commit showed, to put the place back after the next. */
interface Snapshot {
  geometry: Geometry;
  ids: string[];
  indexOf: Map<string, number>;
  scrollTop: number;
}

/** A list that stands alone remembers nothing. */
const NOWHERE: PlaceProps = {
  storageKey: "",
  complete: true,
  isDetour: () => true,
  results: "",
  epoch: 0,
  noteEpoch: () => false,
};

const linkSelector = (id: string) => `[data-album-id="${id.replace(/["\\]/g, "\\$&")}"]`;

function albumIdOf(target: EventTarget | null): string | null {
  return target instanceof Element ? (target.closest("[data-album-id]")?.getAttribute("data-album-id") ?? null) : null;
}

export default function VirtualAlbums(props: Props) {
  const { view, albums, placeholders, fixedColumns, openId, className, style, itemClassName } = props;
  const place = props.place ?? NOWHERE;
  const listRef = useRef<HTMLDivElement>(null);
  const scrollerRef = useRef<HTMLElement | null>(null);
  const [geometry, setGeometry] = useState<Geometry>(UNMEASURED);
  const [scrollTop, setScrollTop] = useState(0);
  const [focused, setFocused] = useState<string | null>(null);
  const [revealed, setRevealed] = useState<string | null>(null);
  const [, setResizes] = useState(0);

  const ids = useMemo(() => albums.map((a) => a.id), [albums]);
  const indexOf = useMemo(() => new Map(ids.map((id, i) => [id, i])), [ids]);
  const entries = albums.length + placeholders;
  const shape: Geometry = geometry.known ? geometry : { ...geometry, columns: fixedColumns ?? 0 };
  const range = drawnRange({ view, entries, geometry: shape, scrollTop });

  const focusedRef = useRef<string | null>(null);
  const snapshot = useRef<Snapshot>({ geometry: UNMEASURED, ids, indexOf, scrollTop: 0 });
  const pendingReveal = useRef<{ id: string; focus: boolean } | null>(null);
  /** An album revealed before layout was measured (the list was covered until
   *  now): where it is was not known, so it is revealed again once it is. */
  const unmeasuredReveal = useRef<string | null>(null);
  /** The offset the code set last, to tell its scroll from the collector's. */
  const codeScroll = useRef<number | null>(null);
  /** The marker in use, until the collector moves, focuses or opens something.
   *  Choosing another at each change would lose the place in tiles, where one
   *  album more moves the marker a slot along its row, not down. */
  const held = useRef<{ marker: Marker; focusedId: string | null; openId: string | null } | null>(null);
  /** This list has shown its view's position. */
  const placed = useRef(false);
  /** The remembered position still to be restored; undefined until read. */
  const pending = useRef<Position | null | undefined>(undefined);
  const latest = useRef({ ids, indexOf, entries, geometry, openId, place, view });
  // First of the layout effects: the others and the listeners read it.
  useLayoutEffect(() => {
    latest.current = { ids, indexOf, entries, geometry, openId, place, view };
  });

  const setScroll = useCallback((el: HTMLElement, top: number) => {
    el.scrollTop = top;
    held.current = null;
    codeScroll.current = el.scrollTop;
    snapshot.current.scrollTop = el.scrollTop;
    setScrollTop(el.scrollTop);
  }, []);

  /** Note the view's position, from what is shown now. */
  const remember = useCallback(() => {
    const el = scrollerRef.current;
    const { ids, indexOf, geometry, openId, place } = latest.current;
    if (!el || el.hasAttribute("inert") || ids.length === 0 || pending.current || place.isDetour()) return;
    const marker = chooseMarker({
      geometry,
      scrollTop: el.scrollTop,
      ids,
      indexOf,
      focusedId: focusedRef.current,
      openId,
    });
    sessionStorage.setItem(
      place.storageKey,
      formatPosition({ ...marker, top: el.scrollTop, results: place.results }),
    );
  }, []);

  const finishReveal = useCallback(
    (link: HTMLElement, focus: boolean) => {
      if (focus) link.focus({ preventScroll: true });
      // Without a measured layout the browser brings the entry into view.
      if (!latest.current.geometry.known) link.scrollIntoView?.({ block: "nearest" });
      // A key, F6 or a closed panel took the collector here: their own move,
      // though the code scrolled for it.
      if (focus) remember();
    },
    [remember],
  );

  const reveal = useCallback<AlbumListHandle["reveal"]>(
    (id, { focus = false, align = "nearest" } = {}) => {
      const { indexOf, entries, geometry } = latest.current;
      const index = indexOf.get(id);
      const el = scrollerRef.current;
      if (index === undefined || !el) return "absent";
      // Its place now is this album, also when the list was covered until now
      // and has not shown a position yet.
      pending.current = null;
      placed.current = true;
      if (geometry.known) {
        const top = revealOffset(index, entries, geometry, el.scrollTop, align);
        if (Math.abs(top - el.scrollTop) >= 0.5) setScroll(el, top);
      }
      unmeasuredReveal.current = geometry.known ? null : id;
      const link = listRef.current?.querySelector<HTMLElement>(linkSelector(id));
      if (link) finishReveal(link, focus);
      else pendingReveal.current = { id, focus };
      // Outside a measured layout the entry must be asked for to be drawn.
      if (!link || !geometry.known) setRevealed(id);
      return "shown";
    },
    [finishReveal, setScroll],
  );

  useLayoutEffect(
    () =>
      registerAlbumList({
        reveal,
        firstInView: () => {
          const el = scrollerRef.current;
          const { ids, geometry: g } = latest.current;
          if (!el || ids.length === 0) return null;
          if (!g.known) return ids[0];
          const row = Math.max(0, Math.ceil((el.scrollTop - g.padTop) / rowPitch(g)));
          return ids[Math.min(ids.length - 1, row * g.columns)];
        },
      }),
    [reveal],
  );

  // The list goes altogether (nothing matches any more) with focus in it.
  useLayoutEffect(() => {
    const list = listRef.current;
    const el = list?.closest<HTMLElement>("[data-library-list]");
    return () => {
      if (el && list?.contains(document.activeElement)) el.focus({ preventScroll: true });
    };
  }, []);

  // A reveal whose entry was not drawn yet. Runs after every commit; the ref
  // makes it act once per reveal.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useLayoutEffect(() => {
    const wanted = pendingReveal.current;
    if (!wanted) return;
    const link = listRef.current?.querySelector<HTMLElement>(linkSelector(wanted.id));
    if (!link) return;
    pendingReveal.current = null;
    finishReveal(link, wanted.focus);
    if (latest.current.geometry.known) setRevealed(null);
  });

  const observer = useRef<{ resize: ResizeObserver; seen: WeakSet<Element>; entry: Element | null } | null>(null);
  useLayoutEffect(() => {
    if (typeof ResizeObserver === "undefined") return;
    observer.current = { resize: new ResizeObserver(() => setResizes((n) => n + 1)), seen: new WeakSet(), entry: null };
    return () => {
      observer.current?.resize.disconnect();
      observer.current = null;
    };
  }, []);
  const watch = (target: Element) => {
    if (!observer.current || observer.current.seen.has(target)) return;
    observer.current.seen.add(target);
    observer.current.resize.observe(target);
  };
  /** The one entry measured for its height: the entry it replaces is let go. */
  const watchEntry = (target: Element) => {
    const o = observer.current;
    if (!o || o.entry === target) return;
    if (o.entry) {
      o.resize.unobserve(o.entry);
      o.seen.delete(o.entry);
    }
    o.entry = target;
    watch(target);
  };

  // After every commit: measure, then keep the place. Each update inside is
  // guarded by what it changes, so it settles.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useLayoutEffect(() => {
    const list = listRef.current;
    const el = list?.closest<HTMLElement>("[data-library-list]") ?? null;
    scrollerRef.current = el;
    if (!list || !el) return;
    watch(el);
    watch(list);
    const entry = list.querySelector(":scope > :not([data-pinned])");
    if (entry) watchEntry(entry);

    // The album the focus was on left the results.
    const lost = focusedRef.current;
    if (lost && !indexOf.has(lost)) {
      focusedRef.current = null;
      setFocused(null);
      const active = document.activeElement;
      if (!active || active === document.body || list.contains(active)) el.focus({ preventScroll: true });
    }

    // Covered by the album panel: nothing is measured, chosen or moved.
    if (el.hasAttribute("inert")) return;
    const measured = entry ? readGeometry(el, list, fixedColumns) : UNMEASURED;
    if (entry && !sameGeometry(measured, geometry)) {
      setGeometry(measured);
      return;
    }

    const before = snapshot.current;
    let otherResults = false;
    if (pending.current === undefined) {
      const saved = parsePosition(sessionStorage.getItem(place.storageKey));
      // Changed in the other view, or from another page.
      otherResults = saved?.results !== undefined && saved.results !== place.results;
      pending.current = saved;
    }
    const own = place.noteEpoch(place.epoch);
    if (own || otherResults) {
      // Search, collection or sort changed: the start, or the open album.
      pending.current = null;
      setScroll(el, 0);
      if (openId) reveal(openId);
    } else if (!placed.current && pending.current === null && ids.length > 0) {
      // A view shows its own position, not the one the other view left.
      if (el.scrollTop !== 0) setScroll(el, 0);
    }
    if (ids.length > 0) placed.current = true;

    if (pending.current && ids.length > 0) {
      const saved = pending.current;
      if (geometry.known) {
        const { id, offset = 0, below } = saved;
        const top = id === undefined ? null : applyMarker({ id, offset, below }, indexOf, entries, geometry);
        const enough = totalHeight(entries, geometry) - geometry.windowHeight >= saved.top;
        if (top !== null || enough || place.complete) {
          pending.current = null;
          setScroll(el, top ?? clampScroll(saved.top, entries, geometry));
        }
      } else if (el.scrollHeight - el.clientHeight >= saved.top) {
        el.scrollTop = saved.top;
        codeScroll.current = el.scrollTop;
        pending.current = null;
      }
    } else if (
      !own &&
      geometry.known &&
      before.geometry.known &&
      (before.ids !== ids || !sameGeometry(before.geometry, geometry))
    ) {
      // A scroll whose event is still to come is the collector's, and must not
      // be undone. Not where the layout changed or the list became too short:
      // there the offset may be the browser's clamp.
      const scrolled =
        sameGeometry(before.geometry, geometry) &&
        Math.abs(el.scrollTop - before.scrollTop) >= 1 &&
        before.scrollTop <= totalHeight(entries, geometry) - geometry.windowHeight + 1;
      const from = scrolled ? el.scrollTop : before.scrollTop;
      const focusedId = focusedRef.current;
      const kept = scrolled ? null : held.current;
      const marker =
        kept && kept.focusedId === focusedId && kept.openId === openId
          ? kept.marker
          : chooseMarker({
              geometry: before.geometry,
              scrollTop: from,
              ids: before.ids,
              indexOf: before.indexOf,
              focusedId,
              openId,
            });
      const put = marker && applyMarker(marker, indexOf, entries, geometry);
      const top = put ?? clampScroll(from, entries, geometry);
      if (Math.abs(top - el.scrollTop) >= 0.5) setScroll(el, top);
      held.current = marker && put !== null ? { marker, focusedId, openId } : null;
      if (scrolled) {
        setScrollTop(el.scrollTop);
        remember();
      }
    }
    if (own) remember();
    const again = unmeasuredReveal.current;
    if (again !== null && geometry.known) {
      setRevealed(null);
      if (reveal(again, { focus: focusedRef.current === again }) === "absent") unmeasuredReveal.current = null;
    }
    snapshot.current = { geometry, ids, indexOf, scrollTop: el.scrollTop };
  });

  // A complete list still too short for the position stays so: go to its end.
  // Only without a measured layout; two frames on, so that entries have theirs.
  useEffect(() => {
    if (!place.complete || geometry.known) return;
    let raf = requestAnimationFrame(() => {
      raf = requestAnimationFrame(() => {
        const el = scrollerRef.current;
        if (!el || !pending.current || latest.current.geometry.known || el.scrollHeight <= el.clientHeight) return;
        setScroll(el, pending.current.top);
        pending.current = null;
      });
    });
    return () => cancelAnimationFrame(raf);
  }, [place.complete, geometry.known, setScroll]);

  // Closing the panel makes its album's place the view's position.
  const wasOpen = useRef(openId);
  useEffect(() => {
    if (wasOpen.current && !openId) remember();
    wasOpen.current = openId;
  }, [openId, remember]);

  useEffect(() => {
    const el = listRef.current?.closest<HTMLElement>("[data-library-list]");
    if (!el) return;
    let frame: number | null = null;
    const onScroll = () => {
      if (el.hasAttribute("inert")) return;
      const { geometry: known } = snapshot.current;
      if (known.known) {
        // A resize the list has not measured yet: the offset is the
        // browser's clamp, not a place anyone chose.
        const size = windowSize(el);
        if (Math.abs(size.width - known.windowWidth) >= 0.5 || Math.abs(size.height - known.windowHeight) >= 0.5) return;
      }
      const byCode = codeScroll.current !== null && Math.abs(el.scrollTop - codeScroll.current) < 1;
      codeScroll.current = null;
      snapshot.current.scrollTop = el.scrollTop;
      // One update a frame, and none while the drawn rows stay the same.
      frame ??= requestAnimationFrame(() => {
        frame = null;
        setScrollTop((previous) => {
          const { view, entries, geometry } = latest.current;
          const rows = (top: number) => drawnRange({ view, entries, geometry, scrollTop: top });
          const a = rows(previous);
          const b = rows(el.scrollTop);
          return a.firstRow === b.firstRow && a.lastRow === b.lastRow ? previous : el.scrollTop;
        });
      });
      if (byCode) return;
      // A scroll of a list that can be scrolled is the collector's.
      if (pending.current && el.scrollHeight <= el.clientHeight) return;
      pending.current = null;
      held.current = null;
      remember();
    };
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      el.removeEventListener("scroll", onScroll);
      if (frame !== null) cancelAnimationFrame(frame);
    };
  }, [remember]);

  const onFocus = (e: FocusEvent) => {
    const id = albumIdOf(e.target);
    focusedRef.current = id;
    setFocused(id);
  };

  const onBlur = (e: FocusEvent) => {
    const to = e.relatedTarget;
    if (to && listRef.current?.contains(to)) return;
    const left = e.target;
    const forget = () => {
      // Still there and no longer focused: the focus moved on. A removed
      // element is dealt with after the commit that removed it.
      if (!left.isConnected || document.activeElement === left) return;
      focusedRef.current = null;
      setFocused(null);
    };
    if (to) forget();
    else queueMicrotask(forget);
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const id = albumIdOf(e.target);
    const from = id === null ? undefined : indexOf.get(id);
    if (from === undefined) return;
    const last = albums.length - 1;
    let to: number;
    if (e.key === "Tab") {
      // Alt: WebKit on macOS reaches links with Option+Tab.
      if (e.ctrlKey || e.metaKey) return;
      to = from + (e.shiftKey ? -1 : 1);
      if (to < 0 || to > last) return;
    } else {
      if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
      const columns = geometry.known ? geometry.columns : (fixedColumns ?? UNRESOLVED_COLUMNS);
      const page = (geometry.known ? pageRows(geometry) : FIRST_ROWS[view]) * columns;
      if (e.key === "Home") to = 0;
      else if (e.key === "End") to = last;
      else if (e.key === "PageDown") to = Math.min(last, from + page);
      else if (e.key === "PageUp") to = Math.max(0, from - page);
      else return;
    }
    e.preventDefault();
    reveal(ids[to], { focus: true });
  };

  // The focused entry (or the one asked for) outside the drawn rows.
  const pinned = [focused, revealed]
    .map((id) => (id === null ? undefined : indexOf.get(id)))
    .filter((i): i is number => i !== undefined && (i < range.firstIndex || i > range.lastIndex))
    .filter((i, n, all) => all.indexOf(i) === n)
    .sort((a, b) => a - b);

  const item = (index: number, held: boolean) => {
    const album = albums[index];
    const positioned: CSSProperties | undefined =
      held && geometry.known
        ? {
            position: "absolute",
            top: Math.floor(index / geometry.columns) * rowPitch(geometry),
            ...(view === "rows"
              ? { left: 0, right: 0 }
              : {
                  left: 0,
                  width: "100%",
                  gridColumnStart: (index % geometry.columns) + 1,
                  gridColumnEnd: (index % geometry.columns) + 2,
                }),
          }
        : undefined;
    return (
      <div
        key={album.id}
        role="listitem"
        aria-posinset={index + 1}
        aria-setsize={albums.length}
        data-pinned={held || undefined}
        className={itemClassName?.(index, entries)}
        style={positioned}
      >
        {props.renderAlbum(album)}
      </div>
    );
  };

  const drawn: ReactNode[] = pinned.filter((i) => i < range.firstIndex).map((i) => item(i, true));
  for (let i = range.firstIndex; i <= range.lastIndex; i++) {
    drawn.push(
      i < albums.length ? (
        item(i, false)
      ) : (
        <div key={`placeholder-${i}`} aria-hidden="true" className={itemClassName?.(i, entries)}>
          {props.renderPlaceholder(i - albums.length)}
        </div>
      ),
    );
  }
  drawn.push(...pinned.filter((i) => i > range.lastIndex).map((i) => item(i, true)));

  return (
    <div
      ref={listRef}
      role="list"
      data-virtual-list={view}
      className={className}
      style={{ ...style, position: "relative", paddingTop: range.padBefore, paddingBottom: range.padAfter }}
      onFocus={onFocus}
      onBlur={onBlur}
      onKeyDown={onKeyDown}
    >
      {drawn}
    </div>
  );
}
