# Dart historical-web verification receipt

The package's `BUILD` and `BUILD_windows` install the local Dart PBT and fuzz
packages before this package, run Dart formatting, static analysis and tests,
and enforce at least 95% native line coverage. The manifest marks both local
harnesses as development dependencies only. Python parity and SAT checks are
reproducible optional checks; they are not part of the portable package build.

## Bounded behavior evidence

`test/assurance_test.dart` exercises the public API and an independent wire
oracle. It replays every HTTP request, response, HTML tree and exchange in the
shared HWEB00 fixture, comparing full trees including ordered attributes and
children. It also checks all request payloads of length zero through two with
both LF and CRLF endings: `(1 + 256 + 256²) × 2 = 131,586` wires. The independent
oracle sees the complete wire, including which terminal CR belongs to framing.

The decoder is checked with all 256 one-octet values: ASCII, including NUL,
is preserved and every octet above `0x7f` is rejected at offset zero. The HTML
scalar validator is checked against all 65,536 single UTF-16 code units; the
2,048 isolated surrogate units reject at offset zero, while every other unit
is retained as text. Further cases cover valid surrogate pairs, representative
scalar boundaries through U+10FFFF, and one concatenated stream of all
1,112,064 Unicode scalar values; the stream remains one text node and matches
exactly.

A seeded VER05 property runs 900 arbitrary request wires against the
independent oracle and checks accepted-address round trips. A seeded VER06
campaign runs 2,500 mutations through both public parsers, checks request
acceptance against the oracle and validates arena ownership. Structural checks
cover 12,000 nested elements, 20,000 flat roots, raw-text modes, omitted list
and glossary closes, first-anchor-attribute behavior, malformed attribute
preservation, immutable snapshots, defensive byte copies and exact error
offsets.

The optional `tests/parity_audit.py` compares complete trees for every shared
HTML fixture plus 5,000 deterministic generated documents. It matched all
5,014 documents with seed `0x48454211` using Python 3.12.14 and Dart 3.12.2.

## Native coverage and controls

On Dart SDK 3.12.2, `dart format --output=none --set-exit-if-changed lib test bin`,
`dart analyze --fatal-infos`, and all eight assurance test cases passed.
The generated source LCOV line counts were 280/283 (98.94%). The native line
gate `dart run coverage:test_with_coverage --fail-under=95` passed. A
supplemental branch and function coverage run with
`--branch-coverage --function-coverage --fail-under=95` also passed and
reported 400/412 combined line and branch obligations (97.09%). Both coverage
runs generated a fresh `coverage/lcov.info`.

Run `verification/negative_controls.sh` from any directory to prove the test
runner rejects a deliberately false assertion and the coverage command rejects
a 100% line threshold. The assertion control exited 1 as expected; the 100%
line control exited 1 after reporting 98.94%, and still generated a fresh
coverage file.
The script removes its temporary test on exit.

The Go build-tool's `-validate-build-files` check passed for the package
metadata and both native fronts. `go run . -root <checkout> -force -dry-run
-language dart -validate-build-files=true` selected `dart/historical-web` and
resolved `dart/fuzz` and `dart/pbt` prerequisites. The exported native graph
reported both dependency edges for Linux, macOS and Windows, and selected
`BUILD_windows` for its Windows front. That front uses `REM # build-tool:
deps = ...` and `cmd`-compatible commands; Windows execution itself was not
available for this receipt.

## Narrow SAT evidence

[`verification/README.md`](verification/README.md) documents the independent
SAT miter for the source's UTF-16 surrogate classification and the bounded
scanner advance. Run the verifier with Python 3 (also under `python3 -O`) and
the repository Go SAT solver. The range-vs-prefix classifier mismatch and the
guarded underflow query are UNSAT; a widened range, altered prefix, and removed
bounds guard are SAT controls.

These tests and SAT queries establish bounded evidence for the named
contracts. They do not prove the whole parser, general HTML5 behavior,
process-wide resource limits, or behavior beyond the stated finite domains
and campaign budgets.
