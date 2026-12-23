# Contract: the decision document

`specs/012-redb-catalog-store/decision.md`, sections in this order:

1. **Rules**, as fixed before measuring.
2. **Measurements**: summary and build tables, machine, commit, dates, cache state.
3. **Inventory**: counts per class and per crate, the hard cases with sketches; the full
   table in `inventory.md`.
4. **Guarantees**: each transactional guarantee and how it would hold, or that it would not.
5. **Lost**, **Gained**, **Costs**: each item with its evidence.
6. **The candidate**: version, licence, maintenance, file-format stability, its own use of
   `unsafe`, single-handle rule.
7. **Recommendation**: the one the rules give; if "move", what part 3 must begin with.
8. **Not verified**.
