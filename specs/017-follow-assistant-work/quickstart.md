# Quickstart: validating spec 017

All runs use a scratch config dir, memory secrets, the generated library and
`--network offline`. Never a real library.

1. **Setup from the preview**: no pairing; tick three albums in Review; Research
   selected; Connect an assistant; create a pairing (or grant
   the named right to one that lacks it); return. Expect a new preview of the
   same three, a notice of what changed, nothing queued until Send.
   `cargo test -p musaic-app --test ops_agent_readiness`, `npx vitest run src/components/ResearchAllDialog`.
2. **Waiting for a prompt**: send with no listener. Review, the album, Activity and the
   dialog's result each say the work waits for a prompt and offer Copy instructions.
3. **A listener arrives**: run the simulated listener (test helper). States move queued →
   claimed (holder named) → running → awaiting review; focus does not move; changes are
   announced.
4. **The race**: `cargo test -p musaic-app --test listener_cycle` covers a request
   between list and cursor, duplicate delivery, two claimants, 26 items, an expired
   claim, cancellation and mixed outcomes.
5. **Revoke and change**: revoke an assistant that holds work (it returns to the queue);
   edit an album with a queued request and claim it (it ends as cancelled, album changed).
   `cargo test -p musaic-app --test delegation`.
6. **The answer on the album**: open the album from the Library; the banner leads to
   that album in Review; the suggestion names its contributor.
7. **Every mode needs approval**: `cargo test -p musaic-app --test research_needs_approval`.
8. **Restart**: restart the app; "last listened" is still a time.
9. **Skill**: `cargo run -p musaic-cli -- catalog --check`.
10. **By keyboard** at 720 × 480 and 1280 × 860, 100% and 200% text.

Not verifiable here: a real host picking up work unprompted, a screen reader, the
packaged window, macOS and Windows beyond CI, and the usability study.
