# Research: Keep cleanup actions inside the visible selection

Anchors were read on `main` at `7d09d67` on 2026-12-22. Paths are relative to the repository root.

## What the code does today

| Finding | Where |
| --- | --- |
| Review reads `album`, `job`, `show`, `kind`, `check`, `ignored`, `all`. There is no `finding` parameter and no row selection. | `frontend/src/pages/Review.tsx` (address parsing near the top of the page component) |
| The list is filtered in the client over all findings (limit 10 000) by `filterReviewItems`. | `frontend/src/hooks/useReview.ts` |
| A section shows 50 rows unless `all=1`; Resolve chains use every filtered item, not only the 50 shown. | `Review.tsx` (`SECTION_ROW_LIMIT`, `siblingsByCheck`) |
| The bulk button needs only a bulk label and `open_count > 0`. `open_count` is library-wide. It is enabled under an album filter and when the filtered list is empty. | `Review.tsx` (the `bulk` value and its button) |
| The bulk dialog receives no album and no filter. Its text does not say "library", name file effects or mention the filter. The research option is ticked by default when an assistant is paired. | `frontend/src/components/BulkQuickFixDialog.tsx` |
| The request is `POST /api/checks/{check}/quick-fix-all[?research=1]` with no body. | `frontend/src/hooks/useChecks.ts` (`streamQuickFixAll`), `frontend/src/lib/bulkRuns.ts` |
| The route reads only `research`. Another parameter is ignored and the whole check runs. | `rust/crates/musaic-api/src/routes/fixes.rs` (`quick_fix_all`), `rust/crates/musaic-api/src/lib.rs` (`.query(&["research"])`) |
| The operation has no subset parameter; the service lists every open finding of the check. `FindingFilter` already has `album_id`, unused here. | `rust/crates/musaic-app/src/ops/fixes.rs`, `rust/crates/musaic-services/src/check_fixes.rs` |
| A single fix is `POST …/findings/{id}/fix` with an optional `{"hint"}`. Empty hint: resolver result applied, remainder delegated. Typed hint: research request only. | `frontend/src/components/FindingFixButton.tsx`, `check_fixes.rs` |
| The hint dialog submits on Cmd/Ctrl+Enter with no composition or pending guard; its explanation is wrong for a typed hint. | `frontend/src/components/DetailSheet/HintDialog.tsx` |
| Enter in the artist-sort field writes sort tags to the whole cluster and advances. | `frontend/src/components/ArtistSortResolveDialog.tsx` |
| Enter in the personal-tags picker adds the first tag even with nothing typed. | `frontend/src/components/MyTagsSection.tsx` |
| The album panel's "Bulk fix ↗" links to the most common open check, without the album. Check labels also drop the album. | `frontend/src/components/DetailSheet/FindingsSection.tsx` |
| A Review row's title is plain text; a separate icon links to the album. | `frontend/src/components/FindingRow.tsx` |
| Unknown album, check or job in the address give a generic empty state or nothing. | `Review.tsx`, `frontend/src/pages/Library.tsx` |
| Failed-request rows use a fixed five-column grid with truncated text; the clickable row has no keyboard role; a `?job=` row is scrolled to but not focused. | `frontend/src/components/JobRow.tsx`, `ResearchGroup.tsx`, `Review.tsx` |
| The search field writes `?q=` and has no Enter handler. The cover address field has none either. No command or menu item triggers a fix. | `frontend/src/components/FilterBar.tsx`, `CoverUploadDialog.tsx`, `frontend/src/lib/commands.ts` |
| No agent tool starts a bulk run. | `rust/crates/musaic-commands`, `docs/agent-tools.md` (no quick-fix tool) |

File effects per check (`check_fixes.rs` dispatch): tags-out-of-sync writes album, sort and track tags; track-gaps writes track numbers and the apply pipeline may rename files to follow them; no-cover-art embeds the cover and writes `cover.jpg`; unidentified-album saves the catalog match and writes no file; inconsistent-artist-sort writes sort tags to every album of a cluster. The first four can delegate.

## Decisions

### R1. Narrowed views withhold the bulk action; no album-scoped bulk run

- **Decision**: Render the bulk action only for a whole check. Do not add an album or finding subset to the bulk run.
- **Rationale**: The prompt keeps new batch preparation for later work and says a check-wide call cannot enforce a subset. A narrowed view always has the single-finding action, which is already scoped.
- **Alternatives**: Pass `album_id` through (the filter supports it): rejected as a new capability that the next prompts design. Disable the button with an explanation: rejected, the spec asks that it is not rendered at all, and a disabled library-wide button on a one-album screen still misleads.

### R2. The run carries the confirmed number; the service refuses on a difference

- **Decision**: `confirmed` is a required query parameter. The service compares it with the listing it already makes and returns `Conflict` with the open count before any event.
- **Rationale**: The dialog's number is a snapshot. Comparing inside the service, on the same listing the loop uses, leaves no window between check and run. A required parameter means an old client is refused instead of running unconfirmed.
- **Alternatives**: Compare in the operation with a separate count: a second query and a window. Send finding ids: large requests and a new subset capability. Optional parameter: an unconfirmed run would still be possible.
- **Goldens**: the recorded Python traces drive the service function directly. The test harness passes the count it lists, so the golden files stay as recorded.

### R3. Unknown query parameters are refused on this route

- **Decision**: The route answers 422 for any query parameter other than `research` and `confirmed`.
- **Rationale**: FR-004. A future or mistaken client that adds `album=` must not get a whole-check run. Keeping the rule in the face is correct: it is parsing.
- **Alternatives**: Ignore unknown parameters (today's behaviour): fails in the unsafe direction.

### R4. Scope is one pure function; nothing is stale while loading

- **Decision**: `reviewScope.ts` classifies the address against loaded data and returns `loading` until the lists it needs are present.
- **Rationale**: One place to test every combination of filter, link, cap and stale state. Principle IV forbids showing unavailable data as empty or gone.
- **Alternatives**: Conditions inline in `Review.tsx` (today): the source of the mismatch.

### R5. Exact count

- **Decision**: `open_count` from the checks list is the number shown and confirmed. The bulk action is withheld when it is missing or has reached the findings list limit (10 000, `FINDINGS_LIST_LIMIT`). Below that, the label says when fewer rows are shown than the action covers.
- **Rationale**: The backend's listing of a check's findings also stops at 10 000 rows, so a larger check could never equal its own count and would be refused forever (R2). Withholding at the limit is what the spec's Assumptions say.

### R6. Single-fix confirmation is a second step of the hint dialog

- **Decision**: Two steps in one dialog; the submit shortcut advances to the review step and never applies.
- **Rationale**: Clarification of 2026-12-22. One dialog keeps focus management simple and lets the collector go back to edit the hint.

### R7. Artist sort from a narrowed view

- **Decision**: Allowed, with a review that lists every album written to and how many lie outside the view.
- **Rationale**: A cluster is one finding and cannot be split; the collector can cancel.

### R8. Research default in the bulk dialog

- **Decision**: Keep the current default (on when an assistant is paired); the delegation is stated in the dialog's text.
- **Rationale**: Changing the default is a product decision owned by the later research prompts. The requirement here is that delegation is named.

### R9. Row title link target

- **Decision**: `/library/<album>?finding=<id>`; the album panel focuses that finding. The album panel's finding links use `/review?check=&album=&finding=`.
- **Rationale**: Clarification of 2026-12-22. It reuses the existing nested route and the existing return-focus behaviour.

### R10. Verification in the real app

- **Evidence test**: the public synthetic library has one cover-less album and the recorded catalog answers are private, so the three-covers test builds a scratch copy with three real cover-less albums and answers offline with synthetic data through the builder's existing seams.
- **Decision**: The `run` skill on a scratch config dir with memory secrets and `--network offline`, a generated library with three cover-less albums, at 720 × 480 and 1280 × 860, keyboard only, with the browser's text size raised.
- **Rationale**: Project rule: never a real library, never live network without a go-ahead. Anything not exercised is listed as unverified in the pull request.
