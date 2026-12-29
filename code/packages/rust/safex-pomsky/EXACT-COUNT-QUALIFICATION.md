# Positive exact-count literal qualification

This records finite CPU Boolean/selected-span qualification of the explicit
`pomsky-v0.12.0-exact-ascii` profile
([SAFEX36](../../../specs/SAFEX36-pomsky-positive-exact-count.md)). It is the
first time this source was compiled or run.

The first section describes the current source. Each "Earlier source" section
records a run at an earlier commit: `f3703c0ef5`, whose review passed with one
LOW finding and one INFO note; `dc91c9e968`, whose review passed with two LOW
findings; and `0b775d2fb5`, which review failed on four findings. None of those
runs is a result of the current source.

## Current source: after the third review

- Source and test commit: `12ba9e6ef33f0bcc8e0f78e622cf015203da1b48`, tree
  `149b99f230216ee15c1dea59bd5f8bf366da8380`. Later commits change Markdown
  only, except the test commit below. Merged main and toolchain are as recorded
  below.
- Test commit `159ae2f209` (tree `de9180dcdf`) adds only a `cfg(test)` seam and a
  test that a refused count reaches the parser with no text; with the clearing
  block deleted that test fails. There the crate BUILD passed 94 tests/doctests,
  and fmt and clippy were clean. Coverage below was not remeasured.

### Findings and changes

1. `.{300}`, `.{1000}`, `C{300}`, `.{0}`, `.{02}` and `x{1000}` were `Syntax`
   while `.{2}` and `x{2}` were `NotImplemented`. In a source the parser rejects,
   a refused number is now `Syntax` only when its `{` is the first token or
   follows a quoted literal. `{0}`, `{257}`, `{02}` and `'a'{257` remain
   `Syntax`. Every one of these was refused before and still is.
2. The earlier changelog entry said unbalanced or nested braces are syntax
   errors without the two exceptions. It now states them.

### Commands and results

Run from `code/packages/rust` at `12ba9e6ef3`, all exit status 0.

| Command | Result |
| --- | --- |
| `bash -e safex-pomsky/BUILD` (from the crate directory) | 93 tests/doctests passed, 0 failed, 0 ignored; capability check passed with 4 unanalyzed dependencies (VER08a G-1) |
| `cargo fmt -p safex-pomsky -- --check` | clean |
| `cargo clippy --locked -p safex-pomsky --all-targets -- -D warnings` | clean |
| `cargo llvm-cov --locked -p safex-pomsky --summary-only` | `exact.rs` 653/698 lines (93.55%), crate 3013/3096 (97.32%) |

`safex-vm` and `safex-rosie` were not rerun: nothing they depend on changed.
The fixture's eligible sources and scope cells pass unchanged.

## Earlier source: after the second review

- Source and test commit: `f3703c0ef54c99a5f9f65617e9fc24083e003d53`, tree
  `739f5ffbeb0c4a588c4ca95b02d8de395c92d77e`. Later commits change Markdown
  only. Merged main and toolchain are as recorded below.

### Findings and changes

1. A zero-led or over-limit number in a source the parser rejects was `Syntax`
   wherever it stood, so `U+0041`, `U+300` and `::0` differed in category from
   `U+41` and `::1`. It is now `Syntax` only when it directly follows `{`, and
   `NotImplemented` otherwise. This also moves bare `0`, `257`, `1000`, `02`,
   `'a' 0`, `'a' 257` and `0{'a'}` to `NotImplemented`. `{0}` and `'a'{257`
   remain `Syntax`. Every one of these was refused before and still is.
2. SAFEX36 section 0 and the README overstated the brace rule. Unbalanced or
   nested braces are `Syntax` only within the five-token ceiling and before any
   second count. Behaviour is unchanged.

### Commands and results

Run from `code/packages/rust` at `f3703c0ef5`, all exit status 0.

| Command | Result |
| --- | --- |
| `bash -e safex-pomsky/BUILD` (from the crate directory) | 92 tests/doctests passed, 0 failed, 0 ignored; capability check passed with 4 unanalyzed dependencies (VER08a G-1) |
| `cargo fmt -p safex-pomsky -- --check` | clean |
| `cargo clippy --locked -p safex-pomsky --all-targets -- -D warnings` | clean |
| `cargo llvm-cov --locked -p safex-pomsky --summary-only` | `exact.rs` 650/695 lines (93.53%), crate 3010/3093 (97.32%) |

`safex-vm` and `safex-rosie` were not rerun: nothing they depend on changed.
The fixture's eligible sources and scope cells pass unchanged.

## Earlier source: after review

- Source and test commit: `dc91c9e968222e52f0eb0135f02e46f9f54f0aa8`, tree
  `5d7d5f25e57303760061c689e61defb4b12aa94b`. Later commits change Markdown
  only. Merged main and toolchain are as recorded below.

### Review findings and fixes

1. Lexing was quadratic on repeated quote-backslash pairs: each quote restarted
   a `COOKED_TEXT` scan to the end of the source. An `UNTERMINATED` token now
   takes the rest of the source. A regression test admits such sources with a
   two-piece budget (three with a leading letter), so a second scan position
   would be refused; it fails against the previous projection. Raising limits
   does not bypass the five-token or piece ceilings.
2. Unterminated quotes were `NotImplemented`; they are `Syntax`.
3. Nested braces were `AnalysisLimit`; unbalanced or nested braces are `Syntax`.
4. Zero and over-limit counts were classified before the structure was known.
   A refused count is now reported only when the shared parser accepts the
   source around it, and its text is cleared before the parser sees it.

The excluded-source test now asserts each category.

A one-off release-build timing, not a benchmark or a test assertion: 64 KiB of
quote-backslash pairs parsed in 1.4 ms and 1 MiB in 8.5 ms. Review measured
321 ms and 22.4 s before the fix.

A source whose `#` comment holds an unmatched quote is reported as `Syntax`,
although upstream reads it as a comment. It was refused either way.

The sibling profiles were not examined or changed for the same lexing cost.

### Commands and results

Run from `code/packages/rust` at `dc91c9e968`, all exit status 0.

| Command | Result |
| --- | --- |
| `bash -e safex-pomsky/BUILD` | 91 tests/doctests passed, 0 failed, 0 ignored; capability check passed with 4 unanalyzed dependencies (VER08a G-1) |
| `cargo fmt -p safex-pomsky -- --check` | clean |
| `cargo clippy --locked -p safex-pomsky --all-targets -- -D warnings` | clean |
| `cargo llvm-cov --locked -p safex-pomsky --summary-only` | `exact.rs` 644/689 lines (93.47%), crate 3004/3087 (97.31%) |

`safex-vm` and `safex-rosie` were not rerun: nothing they depend on changed.
The fixture's 36 eligible sources and 846 scope cells pass unchanged.

## Earlier source: identities

- Source and test commit: `0b775d2fb52b6d3493e70a161045290e900d7445`, tree
  `4180bc52c7518ff010efb62b5701019eb1359e00`. Later commits change Markdown only.
- Source checkpoint it started from:
  `7eaf0bbf5f2bfddc1c40c561ee417551f7b4579a`.
- Merged `origin/main`: `b674d4713b34257f629c733c04d2e6391260998f`, by a normal
  merge with no conflicts.
- Toolchain: `rustc 1.100.0 (0ef1bc386 2026-11-09)`,
  `cargo 1.100.0 (3acc79c0c 2026-11-05)`, `cargo-llvm-cov 0.9.0`,
  aarch64-apple-darwin.

## Earlier source: changes needed after the first compile

- Main had added `case` to `NodeKind::Literal`; lowering now states
  `CaseMode::Exact`, and the shape test asserts it.
- The canonical grammar pair is now compiled from checked-in projections
  (`src/_exact_tokens.rs`, `src/_exact_grammar.rs`), compared byte for byte
  with `grammar-tools` output.
- `{0}` and leading-zero counts were reported as `AnalysisLimit`. They are now
  `UnsupportedSemantics` and `Syntax`.

The 17 tests written before the first run all passed once the `case` field was
supplied. No expectation in them was relaxed.

## Earlier source: commands and results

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

## Earlier source: fixture

All 48 sources of
[`exact-count-observations.json`](fixtures/exact-count-observations.json) run:
the 36 eligible sources give 282 text observations and all 846 scope cells
agree across the official observation, the independent byte-repetition model,
`find` and `is_match`. The 12 excluded sources are all refused, including the 7
the official compiler accepts. The other 5 were refused upstream. The fixture
is retained evidence; no external compiler or matcher ran during these tests.

## Earlier source: negative controls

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

## Earlier source: coverage

`cargo llvm-cov`, debug test profile: `exact.rs` 624/668 lines (93.41%),
both exact projections 100%, crate total 2976/3058 lines (97.32%). This is not
branch coverage. Unexecuted lines in `exact.rs` are mostly internal consistency
refusals that only a faulty shared lexer or parser could reach.

## Scope of conclusions

These are finite cases. They establish no full Pomsky compatibility, resource
equivalence with the official engine, performance result, whole-graph
capability certificate or release approval.
