### Fixed — a resolver reads each file once, within `max_read_bytes` (#22377)

Each package file was capped on its own (`MAX_SOURCE_BYTES`, 1 MiB;
`MAX_MANIFEST_BYTES`, 256 KiB), but nothing capped the total. Each
component's `.mil` was compiled twice: once for its interface, once when
it was loaded. Compiling costs about 1.2 s per MiB in release and 4.6 s
in debug, so 1,024 components of 1 MiB could take about 2.6 hours (INFO,
CWE-400/CWE-770).

- `ResolveBudget::max_read_bytes`, 16 MiB by default (every Mosaic source
  in the repository is 544 KB), and `BudgetLimit::Reads`.
- A component's `.mil` is read, charged and compiled once per resolver.
  A `Model` cache (interface, emit names, descriptor) replaces the
  interface cache, and `load_component` uses it. A failure is cached
  too.
- Every `.mil`, `.mll` and manifest is charged its length after it is
  read and before it is compiled or parsed. A read that passes the limit
  is refused, and so is every later one. The total is per resolver: a
  second resolution reads nothing again.
- A manifest refused during the search-path scan stops the scan. A
  package it did not reach is reported as over budget, not as missing.

Tests (`tests/reads.rs`, 6):
- the exact sum of a package's files resolves, and one byte less is
  refused;
- a second resolution reads nothing;
- a malformed `.mil` past the limit is refused by the budget, not the
  compiler;
- twelve 256 KiB interfaces under 1 MiB are refused;
- a manifest past the limit is refused as over budget;
- the default is pinned.

They do not compile against the old code. Mutants (compiling twice,
never refusing, `>=`, charging after compiling, the scan ignoring a
refusal): 5, all killed.
