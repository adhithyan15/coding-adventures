# Changelog: `brick-kit`

## Unreleased

- Test only (#23056): the toy ROM builder uses `NetlistBuilder::define_once`, so the control for a
  name that leaves the image out now asserts `ModuleExists` instead of a silently shared module.

## 0.1.1

Review round 1 of K1a.

- **Registered module name.** Step 0 requires the lock's `module` to equal the registered module of
  the parameter set; `compare_claim` requires every row of the claim to be about it
  (`Mismatch::Module`). Fixtures made consistent.
- **`check_transition(base, head)`** for the bump rule (same key with another digest, a brick's highest
  version going down, a retired version returning); `check_versions` also refuses an empty current
  set and duplicate committed keys.
- **`Params::canonical`** validates each key and value on its own and refuses `;` and `=` in either
  (two parameter sets could share one string).
- **Blob digests are domain-separated** (`brick-blob 1\nimage <bytes-per-word>|table\n` prefix).
  Digests of v0.1.0 change; nothing has pinned one yet.
- `module_sha_grammar` and the versions reader's `v<N>` probe the `hw_proof::brick` readers instead
  of repeating their grammar (`key::version_word`).
- `Lock::cite_lines` removed: the step-3 line is `Checked::cite_line`, so it exists only for a
  checked lock.
- `check_versions` and `check_transition` index both tables once (`O(n log n)`) and refuse a slice
  over `MAX_VERSION_ROWS`; `render_versions` checks the length before sorting. Removing a brick
  passes `check_transition` (pinned by a test; reintroduction needs history, a K3 follow-up).
  The blob docs state that depth and data width must be their own params keys.
- Tests: real module digests wired into `check_lock`, slug collisions across `;` and hashed against
  literal, damaged-input tests now assert the verdict. The closure contract (the module must be
  reachable from the chip's top; K3 enforces it) is documented.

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
