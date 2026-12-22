# Contract: what a confirmation must say

Every confirmation is built from the check's statement, the scope and, for a single fix, the hint. Wording may be polished; each element in the tables must be present and true.

## Per check

| Check | File effects | Can send to an assistant |
| --- | --- | --- |
| Tags out of sync | Album, sort and track tags are written | Yes |
| Track gaps | Track numbers are written, and file names that include the number are renamed to follow; the catalog match can be saved | Yes |
| No cover art | The cover is embedded in every track and written as the album's cover file; the catalog match can be saved | Yes |
| Unidentified album | No file is changed; the catalog match is saved | Yes |
| Inconsistent artist sort | Single: the chosen sort name is written to every album listed. Bulk: written only for artists whose albums already use exactly one sort name; the others are left for the collector | No |
| Filename mismatch, duplicate tracks, multi-disc layout | Their own preview dialogs state the change (unchanged) | No |

## Bulk confirmation

1. The check by name.
2. "every open finding in your library", and the number.
3. When fewer rows were shown than the number: that it includes findings not shown.
4. The file effects sentence for the check.
5. When the research option is on: a sentence that albums the catalog cannot settle are sent to the assistant, with their names. When it is off and the check can delegate: that nothing is sent.
6. When another bulk run is in progress: that it is, and no start action.
7. After a refusal for a changed count: that the list changed, and the new number.

## Single-fix confirmation (second step of the hint dialog)

| Hint | Must say |
| --- | --- |
| Empty | The album by name; available corrections are applied to its files now (the check's file effects); what cannot be settled is sent to the assistant |
| Typed | The album by name; the album and the hint are sent to the assistant; no file is changed now |
| Research request from the album panel | The album by name; the request and any hint are sent; no file is changed |

A check that has no hint step is not fixed in one click: it gets the same review step, or its shortcut is withheld with a link to the album (FR-018). The unused request form that sent on Enter is removed.

The first step's button reads "Continue". The second step's button names the action ("Apply corrections", "Find and apply cover", "Send to assistant"). "Back" returns to the hint with its text kept.

## Cluster confirmation (artist sort)

The sort name, the list of albums written to, and "N of these are outside the album you are viewing" when opened from a narrowed view.

## Cover dialog

Beside "Apply cover": the image is embedded in the album's files and written as its cover file, replacing the current cover.

## Clear failed

The number removed and that it can include records not listed here.

## Keyboard

- Enter in a text field never activates an applying action.
- Cmd/Ctrl+Enter advances from the hint to the review step only; it is ignored during text composition and while a submission is pending.
- Escape cancels; focus returns to the control that opened the dialog.
- Every statement is in the dialog's description so it is read when the dialog or step opens. The bulk, artist-sort and Clear failed dialogs currently suppress their descriptions; they must announce them, and return focus on close.

## Tests

`frontend/src/lib/fixConsequences.test.ts`: every check the backend lists with a fix has a row; sentences contain the elements above. Dialog tests assert the text for empty and typed hints and that cancelling sends no request.
