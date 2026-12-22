# Quickstart: verifying scoped cleanup actions

Contracts: [bulk fix request](./contracts/bulk-fix-request.md), [Review addresses](./contracts/review-address.md), [consequence statements](./contracts/consequence-statements.md).

## Prerequisites

```bash
(cd frontend && npm ci && npm run build)
# synthetic audio library, once, in a venv outside the repository
cd rust
pip install numpy==2.5.4 soundfile==0.14.0 mutagen==1.48.1 Pillow==13.0.0
python3 testdata/synthetic-library/gen_fixture_library.py
git checkout testdata/synthetic-library/library.manifest.json
```

## Automated checks

```bash
cd rust
cargo test -p musaic-app --test ops_fixes            # confirmed-count refusal; three-covers evidence
cargo test -p musaic-api --test check_fixes_http     # 422 for unknown parameters, 409 with the open count
cargo test -p musaic-api --test inventory --test operations_inventory --test thin_handlers
cargo test -p musaic-app --test ops_boundary

cd ../frontend
npx vitest run src/lib/reviewScope.test.ts src/lib/fixConsequences.test.ts
npx vitest run src/pages/review.test.tsx src/components/BulkQuickFixDialog.test.tsx
npx vitest run src/components/DetailSheet src/components/FindingFixButton.test.tsx
```

Expected: all pass. The Review tests assert that no `/quick-fix-all` request is recorded from any narrowed view.

## In the running app

Never against a real library or `~/.musaic`.

```bash
cd rust
cargo run -p musaic-api -- --config-dir "$(mktemp -d)/config" --verification-memory-secrets --network offline
(cd ../frontend && npm run dev)
```

Point it at a copy of the synthetic library in which three albums have no cover. Check at 720 × 480 and at 1280 × 860, with the keyboard only and with text enlarged:

1. Open one of the three albums, follow its missing-cover finding to Review. Expected: Review shows that album and check, the finding is highlighted and focused, and there is no bulk action.
2. From that view, tab through every control. Expected: only single-finding actions.
3. Clear the album filter. Expected: the bulk action appears with the number 3.
4. Open it. Expected: the confirmation names the check, the library, 3, the embedded cover and cover file, and the assistant sentence when that option is on. Cancel: nothing changes.
5. Open the single fix, type a hint, press Enter. Expected: a new line. Press Cmd/Ctrl+Enter. Expected: the review step, saying the hint is sent and no file changes. Go back, clear the hint, continue. Expected: the review step says corrections are applied.
6. Open `/review?check=no-cover-art&album=0000000000000000`. Expected: a message that the album is no longer in the library, no bulk action, "Reset filters".
7. In an artist-sort finding, press Enter in the field. Expected: nothing is written; the review lists the albums.
8. Open a failed request from its notice. Expected: its row is focused; long errors wrap.

Compare the three albums' files, cover files, catalog matches and research requests before and after steps 1, 2, 4 (cancel), 6 and 7: no difference.

## Reporting

List in the pull request anything above that was not exercised, by step and platform.
