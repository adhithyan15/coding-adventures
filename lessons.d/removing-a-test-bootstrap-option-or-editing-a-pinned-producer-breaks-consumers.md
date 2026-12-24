---
category: TypeScript / JavaScript
---

# Removing a test-bootstrap option or editing a pinned producer breaks consumers that a sparse checkout does not show

PR #22610 replaced `PbtOptions.isCi` with `revealCounterexamples` and was checked
with only `test-bootstrap` checked out. Two things broke outside it:

- `dsp-filters` and `game-clock` tests still passed `isCi`, which fails their
  test type-check (TS2353).
- The DSP filter assurance inventory pins `test-bootstrap/src/pbt.ts` by git blob
  id, so "Repo-wide metadata contracts" failed with `source_drift`.

Do this before pushing a change to a shared test library:

- Search the index, not the working tree, for every removed name:
  `git grep <name> HEAD -- code/packages code/programs`.
- Run `python3 code/scripts/validate_dsp_filter_assurance_inventory.py --repo-root . --self-test`.
  It reads committed blobs, so commit first. Record a reviewed change as a
  current-source migration in both the validator's table and the inventory JSON,
  then refresh the validator's own blob id. Never edit the historical pin.
