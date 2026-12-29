/**
 * useLibraryEventsStream — single subscriber to /api/library-events/stream.
 *
 * Mounted at the App level alongside useJobsStream / useChecksStream.
 * Maps backend `library_events` taxonomy onto TanStack Query cache
 * invalidations so mutation handlers don't have to remember which
 * cache keys to bust after every operation.
 *
 * Division of responsibility with useChecksStream:
 *
 *   useLibraryEventsStream owns the caches an event says changed —
 *     ["albums-snapshot"], ["tracks", id], ["album-resolution", id] (what
 *     the resolver holds; ["album-lookup", id], the answer to a lookup the
 *     collector asked for, is left alone: see useAlbumResolution.ts), and,
 *     on ChecksRerunFinished, ["findings"], ["checks"], ["check"]
 *   useChecksStream keeps what the bus does not carry: the live state of a
 *     running check (the ["checks"] summary on every run start / end),
 *     ignore / unignore (no bus event), and the sweep progress (Activity).
 *
 * The check reruns a mutation triggers run on a background thread, so the
 * relay's event for the mutation reaches this hook BEFORE the rerun has
 * finished: invalidating findings on it would refetch stale data and
 * flicker. The backend therefore publishes ChecksRerunFinished once the
 * rerun's findings are written (post-scan and rename reruns, a background
 * sweep pass, a user-started run), and findings are invalidated on that
 * event only. Because useChecksStream also invalidates findings when a run
 * ends, the handler below reuses a refetch already in flight
 * (cancelRefetch: false) instead of cancelling it and fetching twice.
 *
 * Event → invalidation map (mirrors the bus contract in
 * `musaic/library_events.py`):
 *
 *   AlbumTagsChanged(album_id)        → ["albums-snapshot"],
 *                                       ["tracks", album_id],
 *                                       ["album-resolution", album_id]
 *   AlbumCoverChanged(album_id)       → ["albums-snapshot"]
 *                                       (cover URL is mtime-busted via
 *                                        coverUrl(); see lib/api.ts)
 *   AlbumMbAnchorSet(album_id)        → ["albums-snapshot"],
 *                                       ["album-resolution", album_id]
 *   TrackFingerprinted(album_id)      → ["tracks", album_id],
 *                                       ["album-resolution", album_id]
 *   AlbumRenamed(old, new)            → ["albums-snapshot"]; when
 *                                       old != new, drop tracks/
 *                                       resolution under the old id
 *                                       (gone forever) AND the new id;
 *                                       when old == new (file-only
 *                                       rename) invalidate them
 *                                       instead so open sheets refetch
 *                                       smoothly without a skeleton
 *                                       flicker.
 *   AlbumDeleted(album_id)            → ["albums-snapshot"]; drop
 *                                       tracks/resolution for the id.
 *   LibraryScanCompleted              → broad refresh (snapshot + every
 *                                       per-album tracks/resolution).
 *   BulkBatchCompleted                → same.
 *   ChecksRerunFinished               → ["findings"], ["checks"], ["check"]
 *                                       (prefix-matched; the payload names
 *                                       the checks and albums but every
 *                                       open findings view refetches).
 *   SettingsChanged(keys)             → ["settings"],
 *                                       ["ui-prefs"]
 *   AgentStateChanged(what, ids)      → ["agent", what] (pairings, approvals,
 *                                       activity or changes; prefix-matched,
 *                                       so every state / pairing under it
 *                                       refetches)
 *     what = hosts                    → ["agent", "diagnostics"] (what a host
 *                                       reported, the four facts)
 *     what = pairings                 → also ["agent", "diagnostics"]
 *     what = hosts or pairings        → also ["agent", "research-readiness"]
 *                                       (who may take work and who is
 *                                       listening), ["research", "work"] and
 *                                       ["research", "batches"] (whether
 *                                       queued work is waiting for an agent)
 *     what = work                     → ["research"] (the delegated-work list
 *                                       is ["research", "work"]) and
 *                                       ["agent", "diagnostics"] (last claim)
 *   Album tags / cover / rename /     → also ["agent", "changes"]: whether
 *   missing, scans, bulk batches        an assistant's change can still be
 *                                       undone is derived from the files
 *   ["review"] (the Review snapshot)   → also on AlbumTagsChanged (titles and
 *                                       artists are in it), AlbumRenamed,
 *                                       AlbumDeleted, AlbumMarkedMissing,
 *                                       LibraryScanCompleted,
 *                                       BulkBatchCompleted,
 *                                       ChecksRerunFinished, SettingsChanged
 *                                       (the folder) and AgentStateChanged
 *                                       of work, approvals or an unknown
 *                                       family. An event during a read is
 *                                       owed one more read after it, without
 *                                       cancelling (refreshReview). Not on
 *                                       TrackFingerprinted or
 *                                       AlbumCoverChanged, whose findings
 *                                       follow with ChecksRerunFinished.
 *                                       Its needsNetwork (what the checks have
 *                                       not looked at offline) needs no event
 *                                       of its own: whether the app is offline
 *                                       is fixed when it starts, a restart
 *                                       reopens this stream (`open`), and an
 *                                       album changes with one of the above or
 *                                       a "state" on the checks stream.
 *   what the scans found              → ["scan-summary"], ["scan-records"] and
 *                                       ["scan-record-albums"] on
 *                                       LibraryScanCompleted, BulkBatchCompleted,
 *                                       SettingsChanged and AgentStateChanged
 *                                       of work; summary and albums on
 *                                       AlbumRenamed and AlbumDeleted; the
 *                                       summary on AlbumMarkedMissing and
 *                                       ChecksRerunFinished
 *   research after scans (spec 019)   → ["research-after-scan"]: ScanResearch-
 *                                       Changed (which also refreshes the three
 *                                       scan keys), SettingsChanged,
 *                                       LibraryScanCompleted, BulkBatch-
 *                                       Completed, AgentStateChanged pairings
 *   the automation rule (spec 020)    → ["automation"] and ["automation-runs"]
 *                                       (the runs' details are under it):
 *                                       AutomationChanged (which also refreshes
 *                                       the three scan keys), SettingsChanged,
 *                                       LibraryScanCompleted, BulkBatch-
 *                                       Completed; the runs alone on renames,
 *                                       removals, ChecksRerunFinished and
 *                                       LibraryScanStopped (why a run waits).
 *                                       ["automation-preview"] and
 *                                       ["automation-run-now"] are refreshed by
 *                                       none: they are about to be agreed to.
 *   the cover rule (spec 021)         → ["cover-rule"] and ["cover-runs"] (the
 *                                       runs' details are under it):
 *                                       CoverRuleChanged (which also refreshes
 *                                       the three scan keys), SettingsChanged,
 *                                       LibraryScanCompleted, BulkBatch-
 *                                       Completed; the runs alone on renames
 *                                       and removals. ["cover-rule-preview"]
 *                                       and ["cover-list"] are refreshed by
 *                                       none: they are about to be agreed to.
 *   AlbumMatchRefreshed(album_id)     → nothing: a lookup confirmed the match
 *                                       the album has. The checks it makes
 *                                       run again publish their own.
 *   CoverAttemptsChanged(ids)         → nothing: it wakes the check sweep. The
 *                                       AgentStateChanged of `work` that comes
 *                                       with it refreshes what shows requests.
 *   AlbumSaveChanged(save, album)     → ["album-saves"] only (a report:
 *                                       the save's writes publish their own)
 *   AlbumBatchChanged(batch)          → ["album-batches"] only (a report,
 *                                       likewise: each album's save publishes
 *                                       what it writes)
 *   LibraryScanStopped(reason)        → ["albums-snapshot"] only: an
 *                                       aborted / cancelled / failed scan
 *                                       wrote no album, but a cancelled
 *                                       Rescan leaves the library's
 *                                       scanned_at reset. Nothing per-album.
 *
 * Open comparisons of editions (["album-editions", id] and
 * ["album-editions-preview", …]) are invalidated by none of these: the events
 * are passed to lib/editionStale, which marks what is shown as out of date
 * without replacing it.
 *
 * The preview of a batch (hooks/useBatch) is not in the query cache at all:
 * no event may move what is about to be approved.
 *
 * The preview of "Research all" (["research-preview", …]) is invalidated by
 * none of these either: what is shown is what a confirmation sends at most.
 * Its key is not under ["research"], which the `work` family refreshes.
 *
 * Reconnect resync: EventSource auto-reconnects on transient network
 * drops, but events published during the gap are lost (relay's per-
 * connection queue is dropped on disconnect; on reconnect we get a
 * fresh empty queue and a `ready` sentinel — no replay buffer). The
 * `open` listener below invalidates every bus-driven cache on every
 * open (initial + reconnect) so the client self-heals after any blip.
 * On initial mount the invalidations are cheap (queries are either
 * already in-flight or not yet mounted, both of which dedupe).
 */
import { useEffect } from "react";
import { useQueryClient, type QueryClient, type QueryKey } from "@tanstack/react-query";

import { noteChecksFinished } from "@/lib/scanActivity";
import { UI_PREFS_QUERY_KEY } from "./useUiPrefs";
import { CHECKS_QUERY_KEY, FINDINGS_QUERY_KEY } from "./useChecks";
import { SETTINGS_QUERY_KEY } from "./useJobs";
import { AGENT_CHANGES_QUERY_KEY, AGENT_DIAGNOSTICS_QUERY_KEY, AGENT_QUERY_KEY } from "./useAgents";
import { noteRename } from "@/lib/reviewPass";
import { noteSelectionRename } from "@/lib/reviewSelection";
import { noteEditionEvent } from "@/lib/editionStale";
import { DELEGATED_WORK_QUERY_KEY } from "./useDelegatedWork";
import { RESEARCH_BATCHES_QUERY_KEY } from "./useResearchBatches";
import { RESEARCH_READINESS_QUERY_KEY } from "./useResearchReadiness";
import { ALBUM_SAVES_KEY } from "./useAlbumSaves";
import { ALBUM_BATCHES_KEY } from "./useAlbumBatches";
import { forgetReviewRevision, refreshReview } from "./useReviewSnapshot";
import { refreshSteadily } from "@/lib/refreshSteadily";
import { RESEARCH_AFTER_SCAN_KEY } from "./useResearchAfterScan";
import { AUTOMATION_KEY, AUTOMATION_RUNS_KEY } from "./useAutomation";
import { SCAN_ALBUMS_KEY, SCAN_RECORDS_KEY, SCAN_SUMMARY_KEY } from "./useScanRecords";
import { COVER_RULE_KEY, COVER_RUNS_KEY } from "./useCoverRule";

type EventPayload = {
  album_id?: string;
  old_album_id?: string;
  new_album_id?: string;
  what?: string;
};

export function useLibraryEventsStream() {
  const qc = useQueryClient();

  useEffect(() => {
    const es = new EventSource("/api/library-events/stream");
    // Read again, without cancelling a read that runs: a batch or a Fix all
    // sends events faster than these are answered (lib/refreshSteadily).
    const again = (queryKey: QueryKey) => refreshSteadily(qc, queryKey);

    const onReviewChanged = () => {
      refreshReview(qc);
    };

    // What the scans found (spec 018): the records change with a scan and
    // with the library they belong to, their albums with renames and removals.
    const onScanRecordsChanged = () => {
      again(SCAN_SUMMARY_KEY);
      again(SCAN_RECORDS_KEY);
      again(SCAN_ALBUMS_KEY);
    };
    // Research after scans (spec 019): whether the library was ever scanned,
    // the folder, the database and who may take research are all part of it.
    const onAfterScanChanged = () => again(RESEARCH_AFTER_SCAN_KEY);
    // The automation rule (spec 020): its status, and what its runs hold.
    const onRunsChanged = () => again(AUTOMATION_RUNS_KEY);
    const onAutomationChanged = () => {
      again(AUTOMATION_KEY);
      onRunsChanged();
    };
    // The cover rule (spec 021): its status, and what its runs hold.
    const onCoverRunsChanged = () => again(COVER_RUNS_KEY);
    const onCoverChanged = () => {
      again(COVER_RULE_KEY);
      onCoverRunsChanged();
    };
    const onScanAlbumsChanged = () => {
      again(SCAN_SUMMARY_KEY);
      again(SCAN_ALBUMS_KEY);
    };

    // Whether an assistant's change can be undone is derived from the
    // album's files, so anything that changes them refreshes that list.
    const onAlbumFilesChanged = () => {
      again(AGENT_CHANGES_QUERY_KEY);
    };

    const onAlbumScopedTags = (album_id: string) => {
      onAlbumFilesChanged();
      onReviewChanged();
      again(["albums-snapshot"]);
      again(["tracks", album_id]);
      again(["album-resolution", album_id]);
    };

    const onAlbumScopedCover = (_album_id: string) => {
      onAlbumFilesChanged();
      again(["albums-snapshot"]);
      // Cover URLs are mtime-busted via coverUrl() in lib/api.ts —
      // the snapshot refresh picks up the new dir_mtime and forces
      // <img> elements to re-fetch. No separate cover cache to drop.
    };

    const onAlbumScopedAnchor = (album_id: string) => {
      again(["albums-snapshot"]);
      again(["album-resolution", album_id]);
    };

    const onTrackFingerprinted = (album_id: string) => {
      again(["tracks", album_id]);
      again(["album-resolution", album_id]);
    };

    const onAlbumRenamed = (old_id: string, new_id: string) => {
      onAlbumFilesChanged();
      onReviewChanged();
      onScanAlbumsChanged();
      onRunsChanged();
      onCoverRunsChanged();
      // A row of Review follows its album (skipped, focused, selected).
      noteRename(old_id, new_id);
      noteSelectionRename(old_id, new_id);
      again(["albums-snapshot"]);
      // Two distinct cases — see the AlbumRenamed docstring in
      // library_events.py:
      //   old != new → dir rename, the old album_id is gone forever
      //     (id is sha1(path)). Drop its tracks/resolution caches so
      //     they can't 404 on a future read; invalidate the new id's
      //     so they refetch.
      //   old == new → file-only rename, album id is unchanged.
      //     Invalidate (smooth background refetch), don't remove
      //     (would flip the open sheet's TrackList / ResolutionBadge
      //     to skeleton state mid-chain-apply).
      if (old_id && new_id && old_id !== new_id) {
        qc.removeQueries({ queryKey: ["tracks", old_id] });
        qc.removeQueries({ queryKey: ["album-resolution", old_id] });
        again(["tracks", new_id]);
        again(["album-resolution", new_id]);
      } else {
        const id = new_id || old_id;
        if (id) {
          again(["tracks", id]);
          again(["album-resolution", id]);
        }
      }
    };

    const onAlbumDeleted = (album_id: string) => {
      onReviewChanged();
      onScanAlbumsChanged();
      onRunsChanged();
      onCoverRunsChanged();
      again(["albums-snapshot"]);
      qc.removeQueries({ queryKey: ["tracks", album_id] });
      qc.removeQueries({ queryKey: ["album-resolution", album_id] });
    };

    const onLibraryWide = () => {
      onAutomationChanged();
      onCoverChanged();
      onScanRecordsChanged();
      onAfterScanChanged();
      onAlbumFilesChanged();
      onReviewChanged();
      again(["albums-snapshot"]);
      // Prefix-match every per-album entry — a scan or bulk-fix may
      // have touched any open album, and without this an open
      // DetailSheet would silently render pre-event track data
      // forever (useTracks is staleTime: Infinity).
      again(["tracks"]);
      again(["album-resolution"]);
    };

    const onAlbumMarkedMissing = (album_id: string) => {
      // The album row is preserved (only `missing_since` was set), so
      // tracks/resolution caches are still valid against the cached
      // data — but the snapshot now carries the missing_since marker,
      // which the Library grid uses to grey out the tile and the
      // DetailSheet uses to swap to the "missing" banner. So we only
      // need to bust the snapshot (and the assistant changes, which
      // cannot be undone on a Missing album).
      //
      // We deliberately do NOT removeQueries on ['tracks', id] /
      // ['album-resolution', id] — keeping the cached data means the
      // DetailSheet can still display the album's known metadata when
      // the user opens a Missing tile.
      onAlbumFilesChanged();
      onReviewChanged();
      again(SCAN_SUMMARY_KEY);
      again(["albums-snapshot"]);
      // No-op album_id reference; consumers read it from the snapshot.
      void album_id;
    };

    const parse = (ev: MessageEvent): EventPayload | null => {
      try { return JSON.parse(ev.data); } catch { return null; }
    };

    es.addEventListener("open", () => {
      noteEditionEvent({ name: "open" });
      resyncAllBusCaches(qc);
    });

    es.addEventListener("AlbumTagsChanged", (ev) => {
      const p = parse(ev as MessageEvent);
      if (p?.album_id) {
        noteEditionEvent({ name: "AlbumTagsChanged", albumId: p.album_id });
        onAlbumScopedTags(p.album_id);
      }
    });
    es.addEventListener("AlbumCoverChanged", (ev) => {
      const p = parse(ev as MessageEvent);
      if (p?.album_id) {
        noteEditionEvent({ name: "AlbumCoverChanged", albumId: p.album_id });
        onAlbumScopedCover(p.album_id);
      }
    });
    es.addEventListener("AlbumMbAnchorSet", (ev) => {
      const p = parse(ev as MessageEvent);
      if (p?.album_id) {
        noteEditionEvent({ name: "AlbumMbAnchorSet", albumId: p.album_id });
        onAlbumScopedAnchor(p.album_id);
      }
    });
    es.addEventListener("TrackFingerprinted", (ev) => {
      const p = parse(ev as MessageEvent);
      if (p?.album_id) onTrackFingerprinted(p.album_id);
    });
    es.addEventListener("AlbumRenamed", (ev) => {
      const p = parse(ev as MessageEvent);
      noteEditionEvent({ name: "AlbumRenamed", albumId: p?.old_album_id, newId: p?.new_album_id });
      onAlbumRenamed(p?.old_album_id ?? "", p?.new_album_id ?? "");
    });
    es.addEventListener("AlbumDeleted", (ev) => {
      const p = parse(ev as MessageEvent);
      if (p?.album_id) {
        noteEditionEvent({ name: "AlbumDeleted", albumId: p.album_id });
        onAlbumDeleted(p.album_id);
      }
    });
    es.addEventListener("AlbumMarkedMissing", (ev) => {
      const p = parse(ev as MessageEvent);
      if (p?.album_id) {
        noteEditionEvent({ name: "AlbumMarkedMissing", albumId: p.album_id });
        onAlbumMarkedMissing(p.album_id);
      }
    });
    es.addEventListener("LibraryScanCompleted", () => {
      noteEditionEvent({ name: "LibraryScanCompleted" });
      onLibraryWide();
    });
    es.addEventListener("BulkBatchCompleted", () => {
      noteEditionEvent({ name: "BulkBatchCompleted" });
      onLibraryWide();
    });
    es.addEventListener("ChecksRerunFinished", () => {
      // Findings are written by the time this arrives. A refetch that
      // useChecksStream's run-ended invalidation already started is reused.
      noteChecksFinished();
      const reuse = { cancelRefetch: false };
      qc.invalidateQueries({ queryKey: FINDINGS_QUERY_KEY }, reuse);
      qc.invalidateQueries({ queryKey: CHECKS_QUERY_KEY }, reuse);
      qc.invalidateQueries({ queryKey: ["check"] }, reuse);
      onReviewChanged();
      again(SCAN_SUMMARY_KEY);
      // A run that waited for these checks no longer says so.
      qc.invalidateQueries({ queryKey: AUTOMATION_RUNS_KEY }, reuse);
    });
    es.addEventListener("SettingsChanged", () => {
      // Another window saved a setting, a key or a UI preference.
      noteEditionEvent({ name: "SettingsChanged" });
      again(SETTINGS_QUERY_KEY);
      again(UI_PREFS_QUERY_KEY);
      onReviewChanged();
      // The library folder may be another one.
      onScanRecordsChanged();
      onAfterScanChanged();
      // The cleanup mode, or a rule's consent.
      onAutomationChanged();
      onCoverChanged();
    });
    es.addEventListener("AutomationChanged", () => {
      onAutomationChanged();
      onScanRecordsChanged();
    });
    es.addEventListener("CoverRuleChanged", () => {
      onCoverChanged();
      // A scan's sentence says how its list stands.
      onScanRecordsChanged();
    });
    es.addEventListener("AgentStateChanged", (ev) => {
      // A pairing, an approval, an activity record or a change record
      // changed. `what` names
      // the family; an unknown or missing one refreshes all of them.
      const what = parse(ev as MessageEvent)?.what;
      if (what === "work") {
        onReviewChanged();
        // A restored snapshot says so here: its records are another epoch's.
        onScanRecordsChanged();
        again(["research"]);
        again(["jobs"]);
        again(AGENT_DIAGNOSTICS_QUERY_KEY);
        return;
      }
      // Who may take work and who is listening (spec 017): the readiness, and
      // what says it is waiting, in Review and per batch.
      const readinessChanged = () => {
        // "Waiting for an assistant" in Review follows these too.
        again(DELEGATED_WORK_QUERY_KEY);
        again(RESEARCH_READINESS_QUERY_KEY);
        again(RESEARCH_BATCHES_QUERY_KEY);
      };
      if (what === "hosts") {
        again(AGENT_DIAGNOSTICS_QUERY_KEY);
        readinessChanged();
        return;
      }
      const known =
        what === "pairings" || what === "approvals" || what === "activity" || what === "changes";
      again(known ? [...AGENT_QUERY_KEY, what] : AGENT_QUERY_KEY);
      if (what === "approvals" || !known) onReviewChanged();
      // A new pairing has its facts ("Paired") before its host ever connects.
      if (what === "pairings") {
        again(AGENT_DIAGNOSTICS_QUERY_KEY);
        readinessChanged();
        // Who may take research is part of what was agreed to.
        onAfterScanChanged();
      }
    });
    // What became of a scan's research changed (spec 019).
    es.addEventListener("ScanResearchChanged", () => {
      onScanRecordsChanged();
      onAfterScanChanged();
    });
    // A save was recorded, advanced, ended or was dismissed. A report: the
    // writes publish their own events.
    es.addEventListener("AlbumSaveChanged", () => {
      again(ALBUM_SAVES_KEY);
    });
    es.addEventListener("AlbumBatchChanged", () => {
      // Twice a second while a batch runs, beside each album's own events.
      refreshSteadily(qc, ALBUM_BATCHES_KEY);
    });
    es.addEventListener("LibraryScanStopped", () => {
      again(["albums-snapshot"]);
      onRunsChanged();
    });

    es.addEventListener("error", () => {
      // EventSource auto-reconnects; the "open" listener above
      // re-invalidates on every (re)connect to catch up on events
      // that were published during the disconnect window.
    });

    return () => es.close();
  }, [qc]);
}

/**
 * Re-invalidate every bus-driven cache. Fires on every EventSource
 * `open` event (initial connect AND every auto-reconnect) so a
 * transient SSE drop can't leave caches indefinitely stale — staleTime
 * is Infinity on most of these, so refetch-on-focus won't save us.
 *
 * Findings/checks/check are not resynced here: useChecksStream's
 * /api/checks/stream channel refreshes them on every run start and end.
 */
function resyncAllBusCaches(qc: QueryClient): void {
  // The app may have restarted: its snapshot numbers start over.
  forgetReviewRevision(qc);
  refreshReview(qc);
  qc.invalidateQueries({ queryKey: ["research"] });
  qc.invalidateQueries({ queryKey: ["albums-snapshot"] });
  qc.invalidateQueries({ queryKey: ["tracks"] });
  qc.invalidateQueries({ queryKey: ["album-resolution"] });
  qc.invalidateQueries({ queryKey: AGENT_QUERY_KEY });
  qc.invalidateQueries({ queryKey: ALBUM_SAVES_KEY });
  qc.invalidateQueries({ queryKey: ALBUM_BATCHES_KEY });
  qc.invalidateQueries({ queryKey: SCAN_SUMMARY_KEY });
  qc.invalidateQueries({ queryKey: SCAN_RECORDS_KEY });
  qc.invalidateQueries({ queryKey: SCAN_ALBUMS_KEY });
  qc.invalidateQueries({ queryKey: RESEARCH_AFTER_SCAN_KEY });
  qc.invalidateQueries({ queryKey: AUTOMATION_KEY });
  qc.invalidateQueries({ queryKey: AUTOMATION_RUNS_KEY });
  qc.invalidateQueries({ queryKey: COVER_RULE_KEY });
  qc.invalidateQueries({ queryKey: COVER_RUNS_KEY });
}
