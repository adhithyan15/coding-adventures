# Changelog

## [Unreleased]

### Fixed

- The BUILD fuzz passes are bounded by executions, not by a clock (#22702):
  `FuzzChangeList` 300000x, `FuzzNewChangeSet` 150000x. Under Go 1.26.1 a
  `-fuzztime` duration that expires can fail the run with `context deadline
  exceeded` and no failing input. A failing input still fails the build.

### Changed

- `Query`'s documentation now says what the shared point is when two
  revisions have no common ancestor: From itself, as for a store without
  ancestry (KILN19 §3, issue #21781). No code changed; the git adapter
  implements the rule.

## [0.1.0] - 2026-12-17

### Added

- The `ChangeProvider` port (KILN19).
  - Opaque `Revision` tokens, and a `Query{From, To}`.
  - Three neutral kinds: `Added`, `Modified` and `Deleted`.
  - A canonical, opaque `ChangeSet`, built only by `NewChangeSet`: validated,
    sorted and deduplicated, with copy-returning accessors.
- `ChangesOrEverything`, which fails closed. Every error, timeout, invalid
  query or exceeded limit becomes "everything changed", with a closed
  `Outcome`. It reports one structured `Event` to an injected `Recorder`.
- Errors as values: a closed `Problem` enum, and `*Error` with an index.
  There is no `fmt`, and error text never includes paths or revisions.
- `tokens.go` for stable machine tokens, and `messages.go` for an English
  `Messages` catalog that can be translated.
- `RenderEvent`, which writes key=value log lines using only `strconv`.
- The `kiln.change-list/1` format. It has a strict decoder and a canonical
  encoder, is bound to its query, and has the `ChangeList` provider.
- `simulated`: a scripted `Provider` (answer, error, hang, late answer) and
  a collecting `Recorder`, for tests.
- Portable-path rules in `ValidatePath` (`ProblemNotPortable`). Refused:
  - trailing dots or spaces;
  - Windows device names;
  - the characters `< > " | ? *`;
  - `~` followed by a digit;
  - combining marks and invisible format characters.
- `DecodeChangeList` reads line by line and stops at `MaxChanges`, so its
  memory is bounded by the limits rather than the input size.
- More Windows device names (`CONIN$`, `CONOUT$`, `CLOCK$`, superscript
  `COM`/`LPT` digits), with trailing spaces before the extension ignored.
  Hangul jamo and compatibility characters that normalize to another
  character are refused too.
- Tests at 100% statement coverage, plus:
  - two fuzz targets;
  - an import allowlist that keeps out `fmt` and host packages;
  - a check that fails on inline sentences outside `messages.go` and
    `tokens.go`.
