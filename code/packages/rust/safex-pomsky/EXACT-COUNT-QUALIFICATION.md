# Positive exact-count literal qualification

This records finite CPU Boolean/selected-span qualification of the explicit
`pomsky-v0.12.0-exact-ascii` profile
([SAFEX36](../../../specs/SAFEX36-pomsky-positive-exact-count.md)). It is the
first time this source was compiled or run.

## Identities

- Source and test commit: `0b775d2fb52b6d3493e70a161045290e900d7445`, tree
  `4180bc52c7518ff010efb62b5701019eb1359e00`. Later commits change Markdown only.
- Source checkpoint it started from:
  `7eaf0bbf5f2bfddc1c40c561ee417551f7b4579a`.
- Merged `origin/main`: `b674d4713b34257f629c733c04d2e6391260998f`, by a normal
  merge with no conflicts.
- Toolchain: `rustc 1.100.0 (0ef1bc386 2026-11-09)`,
  `cargo 1.100.0 (3acc79c0c 2026-11-05)`, `cargo-llvm-cov 0.9.0`,
  aarch64-apple-darwin.

## Changes needed after the first compile

- Main had added `case` to `NodeKind::Literal`; lowering now states
  `CaseMode::Exact`, and the shape test asserts it.
- The canonical grammar pair is now compiled from checked-in projections
  (`src/_exact_tokens.rs`, `src/_exact_grammar.rs`), compared byte for byte
  with `grammar-tools` output.
- `{0}` and leading-zero counts were reported as `AnalysisLimit`. They are now
  `UnsupportedSemantics` and `Syntax`.

The 17 tests written before the first run all passed once the `case` field was
supplied. No expectation in them was relaxed.

## Commands and results

Run from `code/packages/rust`, all exit status 0.

| Command | Result |
| --- | --- |
| `bash -e safex-pomsky/BUILD` | 87 tests/doctests passed, 0 failed, 0 ignored; capability check passed with 4 unanalyzed dependencies (VER08a G-1) |
| `bash -e safex-vm/BUILD` | 604 passed, 0 failed, 14 ignored |
| `bash -e safex-rosie/BUILD` | 48 passed, 0 failed, 0 ignored |
| `cargo fmt -p safex-pomsky -- --check` | clean |
| `cargo clippy --locked -p safex-pomsky --all-targets -- -D warnings` | clean |
| `cargo llvm-cov --locked -p safex-pomsky --summary-only` | see below |

The `safex-vm` and `safex-rosie` runs were made at
`71feea433b`; the later commit changes only `safex-pomsky`.

The repository monkey-patch `check` could not pass in this sparse checkout,
because it reports every file outside the checkout as unreadable. Its
`inventory --rev HEAD` mode, run at `71feea433b`, lists no finding under
`safex-pomsky`. CI's full-tree run remains the gate.

## Fixture

All 48 sources of
[`exact-count-observations.json`](fixtures/exact-count-observations.json) run:
the 36 eligible sources give 282 text observations and all 846 scope cells
agree across the official observation, the independent byte-repetition model,
`find` and `is_match`. The 12 excluded sources are all refused, including the 7
the official compiler accepts. The other 5 were refused upstream. The fixture
is retained evidence; no external compiler or matcher ran during these tests.

## Negative controls

- Exact and one-under boundaries for source bytes, pieces, descriptor bytes,
  coordinate work, pre-CST work, count digits, count, parser depth, CST visits,
  decoding work, literal bytes, AST nodes, AST storage, expanded bytes,
  lowering work, IR nodes and IR storage; core `max_repeat` stays a core error.
- An owned storage value shows that seven decoded-body ledgers refuse before
  the first reservation, that lowering refuses before any IR reservation, and
  that each refused reservation is typed.
- Test-only faults for a wrong token ordinal, shifted range, dropped or
  reordered suffix, repetition of the last scalar, wrong upper bound, erased
  repeat, and a dangling child that checked construction rejects.
- Counts 0, 257 and leading zeroes; empty, control, DEL and non-ASCII bodies;
  every ASCII byte in both quotings; other space-like scalars; malformed source.
- Result, usage and execution report equal those of hand-authored IR across a
  sweep of match-step and decode-step budgets.

Spacing inside the braces (`'a'{ 3 }`) is accepted, because SAFEX36 section 0
allows the four trivia bytes around every token. Spacing that splits the digits
is refused.

## Coverage

`cargo llvm-cov`, debug test profile: `exact.rs` 624/668 lines (93.41%),
both exact projections 100%, crate total 2976/3058 lines (97.32%). This is not
branch coverage. Unexecuted lines in `exact.rs` are mostly internal consistency
refusals that only a faulty shared lexer or parser could reach.

## Scope of conclusions

These are finite cases. They establish no full Pomsky compatibility, resource
equivalence with the official engine, performance result, whole-graph
capability certificate or release approval.
