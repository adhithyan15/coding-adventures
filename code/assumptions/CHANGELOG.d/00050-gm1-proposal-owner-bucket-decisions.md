## Unreleased (proposal only)

### Changed
- `buckets-v2.proposed.json` now carries the owner's VER11a bucket decisions of
  2026-11-23, confirmed by the owner on 2026-12-07:
  - `kernel.logic.consistent` (new id) is proposed as an **(a) floor** (Q5), not (c),
    open. A floor is never discharged and does not hold back rung 5.
  - `wir.cost.step-model` and `wir.memory.provenance-model` move from (c) to **(b)**
    (Q7), closed by the signed statement sign-off.
  - Counts after: 97 ids, (a) 36, (b) 12, (c) 49.
- `catalogue-v2.proposed.json`: only the `notes` of the new `kernel.logic.consistent`
  entry changes. The 84 existing entries stay byte-identical.
- `PROPOSED-gm1-registration.md`: adds a "Bucket decisions this revision carries"
  section, updates the counts, and corrects the structure-check row. 9 of the 13 new
  entries fail on `family`, not 13; the four in `spec` and `tcb` pass. Signing step 3
  now also says to render the moved buckets in VER31 section 3.5.

### Unchanged
- `catalogue-v1.json`, `buckets-v1.json`, `evidence-kinds.json` and `non-claims.json` are
  byte-identical. Still unsigned, so nothing the gate reads changes, and no report's
  catalogue pin changes.
