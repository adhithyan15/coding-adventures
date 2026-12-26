# Changelog

## [Unreleased]

- For the pilot gate (KILN22 slice 2): the pack implements `Comparer`, reading
  the TAP and coverage files a package's `BUILD` leaves, and names the test
  file pattern, the test tooling that is part of the judge and its further gate
  paths. It also implements `LocalDependent`, naming each `file:` dependency;
  a name taken from two places is refused.
- Range judge follow-ups (#22706). Looking for a quote before a comment now
  runs once over a line, so a long line without one no longer takes quadratic
  time (200 KiB: 31 s before, 10 ms after); the measurements are unchanged.
  A raw coverage value that is skipped may nest at most 64 deep (63 MiB of `[`
  cost 2.7 GiB before). The `gaps` fixture gains a `do`-`while` condition, the
  update of a loop that never runs and a throw inside `try`, and each fixture
  records the Node version that made it, checked against the pin.
- Range judge (KILN22 section 4.5, #22620): a `ts-node-test` action now also
  gates each source on the share of its mapped positions that V8's raw block
  ranges show as run (95%), and on every function having run. Unexecuted code
  with no mapping counts against the file. The line, branch and function floors
  are unchanged. New failures: `range-coverage`, `range-uncalled-function`,
  `range-not-measured`, `range-unreadable`. "Covered" is what V8 reports as
  executed; some skipped code reads as covered (listed in the README).
- Review fixes to the range judge: raw coverage is decoded token by token, with
  strict keys and limits applied before memory is held; a source is matched to
  exactly its own built file; a `//` inside a string no longer hides the rest of
  an unmapped line.
- The `npm-cli` pin is 11.13.0, the version CI installs over the one Node
  22.23.5 bundles (10.9.9, the first pin, which failed every pilot test on
  Linux CI). On Windows CI now also installs it beside `node.exe`.
- The build tool now admits this unit as the Go package `go/kiln-plugins/npm`,
  with `go.mod` dependency edges, so the BUILD no longer runs Kiln's pilot
  tests itself: a change here selects `go/programs/kiln`, whose BUILD runs
  them.
- First version (KILN22 slice 1): the `npm-ci`, `ts-build` and `ts-node-test` rules and the test gate.
- Compiler configurations must list exactly the declared sources
  (`compile-list-mismatch`); a `dep:` action takes its dependency's list.
- Every `tsconfig*.json` the declarations name is checked for patterns, also
  one that no action compiles with.
- Security review of slice 1: shipped code is only what is under `src/` and is
  measured; configurations, manifests and lockfiles are read with exact keys;
  compiler options are an allow list; the install takes only the locked
  registry; sibling numbering in reports is linear.
- Second review: a source's own source map could mark code that never ran as
  covered. Test compiles now need `sourceMap: true`, and no source or test may
  contain `sourceMappingURL` or `sourceURL`. Every import form is held to
  builtins and declared packages; lockfile addresses must be the entry's own.
- Third review: sources, tests and compiler configurations follow one text rule
  (`source-text-encoding`), since line separators, lone carriage returns and
  UTF-16 made the tools read different files. A package imports itself only by
  its exact name, its manifest has no `exports` or `imports`, and escaped
  letters in sources are refused.
- Fourth review: an uncalled function on one line passed, so every function
  must be called (`function-coverage`). The 95/95 gate counts lines, branches
  and functions as Node reports them, so it catches missing tests but not code
  deliberately hidden on a line inside a called function; a range-based judge
  using raw V8 coverage is tracked as follow-up work.
