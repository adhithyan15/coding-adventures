# Changelog: `brick-kit`

## 0.1.0

Initial release: ING05 slice K1a (issue #21569), re-scoped after K1b so that the receipt side
(`brick-claim` and `brick-cite` lines, `claim-sha`, required obligations) is **reused** from
`hw_proof::brick` and not written again.

- `key`: `BrickKey` `(name, version, params, module-sha)`, `Params` (canonical params), the slug and
  the row-id prefix, `module_sha_grammar`.
- `blob`: canonical encodings and digests of a ROM image (trailing zero words trimmed) and a decode
  table (three little-endian `u64` per record, sorted by `base`; misaligned or overlapping tables
  refused before hashing).
- `names`: `check_module_names` (module names are pure and injective in the params) and
  `module_name_grammar`.
- `registry`: `Registry` / `Registration` (kind, declared invariants, parameter sets): slug
  collisions, shared module names, grammar, atomic failure; `compare_claim` / `compare_receipt`
  hold claims against the registration; `specs` feeds `gen_brick`; `version_rows` feeds the table.
- `lock`: the `bricks.lock` reader and writer (`CiteLine` under the verb `brick`), strict and capped.
- `check`: `check_lock` for ING05 2.5 steps 0 to 2 (registered, module digest, claim complete,
  reliance in the claim, closed and above the minimum, kind and invariants as registered).
- `versions`: the `brick-versions.lock` table and `check_versions` (a module-sha change without a
  `vN` bump fails; a bump rewrites the table).
- Tests: unit and doctests, hostile corpora at every position, real netlists for the blob and
  versions tests (dev-dependencies only: `hnl-builder`, `hnl-flat`).
