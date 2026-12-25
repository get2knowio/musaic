# Quickstart: verifying spec 019

Use a scratch config dir, memory secrets, `--network offline`, and a copy of generated
data; pair the bundled CLI as the assistant.

1. Off by default: scan with new unresolved albums → no request.
2. Settings → Cleanup with no assistant → not offered. Pair one → offered; turn on →
   queue unchanged.
3. Add three albums (two unresolved); scan; when checks are final → two requests in one
   "after scan" group; Activity says so. Scan again → none.
4. Kill the server after the scan commits and before dispatch; restart → exactly two.
5. Pair a second assistant → paused; scan → none; agree again → next scan dispatches,
   the paused scan does not.
6. Restore a backup → paused. Change the library folder → paused.
7. Turn off → no dispatch; "Cancel waiting requests" cancels only that group.
8. A scan started through the assistant's tool → no dispatch.
9. Files, catalog decisions and approvals identical before and after every step.
10. Keyboard only at 720 × 480 and 1280 × 860, at 100% and 200% text.

Offline, a check that needs the network is never final: mark the new albums identified in
the scratch database, as spec 018's verification did, or the dispatch waits (which is
itself step 5 of User Story 2).
