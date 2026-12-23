## [Unreleased]

- Route variable-binding queries through SLD verification only, matching the
  execution CLI. Previously the LR pass added empty placeholder proofs, so even
  fully byte-anchored recall could not report `fully_verified:true`. Share the
  recursive variable detector between binaries; mixed-query regression tests
  preserve ground-hypothesis verification and missing-snapshot failures.

- `facts_mitosisphaseordinalposition_e2e` now pins each proof step's citation
  individually (#14745). The rule carries an inline copy of
  `ordinal-numbers.adj`'s citation, so whole-output `contains` needles were
  satisfied by either copy and truncating the library's own `source` stayed
  green. A new `tests/common/steps.rs` helper parses the CLI JSON and asserts the
  rule, `mitosis_phase_order` and `ordinal_number` steps (found by goal
  predicate) each carry their own source/locator/trust and no corroborations.
  Test-only; no `.adj` data or Cargo changes.
- Envelope pins in the `facts_*_e2e` `the_framing_envelope_never_reaches_an_answer*`
  tests now assert on the table's own envelope instead of a whole-file substring
  (#15184). New `tests/common/envelope.rs` (`table_envelope`) strips `%` comments
  string-aware, requires exactly one `table` block, and returns only the
  `source`/`locator`/`trust` lines at the table's own brace depth, so a mis-indented
  row block, a second `table`, or a comment carrying the text can no longer
  satisfy the pin. It panics if the file has zero or several tables or no envelope.
  Converted: anatomy, brainparts, elementgroups, energyforms, eyeparts,
  flowerparts, heredityterm, planttropisms, respiratoryparts, speleothemaltname.
- Test hygiene: `tests/explain_corroborations_e2e.rs` now takes its temp
  directories from the shared `tests/common/scratch.rs` helper (randomly named,
  created exclusively, removed on drop) instead of a local predictable
  `temp_dir()/adjcli_13898_<tag>_<pid>` path. `write_case` returns the guard with
  the path so the directory lives as long as the CLI runs.

- Test fix (#15430): the facts e2e "no `cites`" arms matched only a line that
  began with `cites`, so a corroboration appended to an existing row line passed.
  Eighteen such arms now call `common::has_code_word(&body, "cites")`, which
  scans ADJ tokens outside comments and strings. Each of those files gains
  `mod common;`. A line-start COUNT has the same blind spot, so a new
  `common::count_code_word` now drives the `cites` counts in `mitosisphases`,
  `idiommeaning`, `landforms` and `landformsecondaryfeature`. `has_code_word` is
  now `count_code_word > 0`. Where a test still collects `cites` lines for their
  positions or text (the curly-apostrophe check), it selects them from the CODE
  view (`common::raw_lines_where_code`: comments dropped, string contents
  blanked) and reads the original text at those indices, then asserts that the
  selection's length equals the token count. A `cites` in a multi-line string,
  or off the line start, can therefore not hide from or pad those checks.
- Shipped-table scans no longer start at a bare `find("table <name>")`. The
  shared `common::table_onward` asserts that everything above the declaration
  is comment-only and that the declaration is the first code on its line, then
  slices from that line. A `cites` added to a preamble fails the test, and a
  lookalike inside a comment or string cannot start the scan mid-string.

- `--explain` renders a premise's `cites` corroborations (#13898). A table has
  one primary `source` envelope, so a row grounded by another sentence carries
  it as a corroboration; the JSON listed these but the human view dropped
  them and showed the row under an unrelated sentence. Each now appends
  ` also cited "SOURCE" locator "LOCATOR"` to the citing line, in source order.
  All untrusted citation text (`source`, `locator`, pinned `quote`, and
  corroborations) is now escaped by one sanitiser: `"` and `\` are
  backslash-escaped, C0 controls fold to spaces, and DEL, C1 controls and
  Unicode bidi marks render visibly as `\u{XXXX}`. A hostile quote such as
  `x" @0 also cited "https://trusted.gov" locator "p1` can therefore no longer
  forge an offset or a corroboration, nor can a span forge a line or reorder
  text (Trojan Source). Benign text renders byte-identical; the pinned-quote
  output now escapes embedded `"` and `\` (previously raw). Premises
  without corroborations are unchanged. JSON output is unchanged (it already
  carried both).
- `--explain` renders the SLD chain behind a ground `argument` thesis as an
  argument section. Ground queries never flow through recall, so a ground
  thesis decides determinate with an empty differential proof and previously
  rendered a single byte while the JSON reported a leader (#14984). Only
  ground queries SLD actually proves are included, so plain hypotheses, pure
  computations, and unprovable goals render exactly as before. The ranked
  warnings now also render exhaustively (no-prior, no-contributions, and
  degenerate arms join the two predicate arms).
- Quote byte-anchors are visible in CLI output. A `quote TEXT at OFFSET
  snapshot SHA256` pin was parsed and validated but reached neither the JSON
  nor `--explain` (#14979). Citations now carry `"quote":{"text","byte_offset"}`
  plus the `"snapshot"` hash in JSON, and `--explain` appends
  `quote "TEXT" @OFFSET` to the citing line. Clauses without a pin omit every
  new field, so quoteless output stays byte-for-byte unchanged.
- End-to-end tests get a private `TempDir` each (#14440). The `scratch()`
  helper in 521 `tests/*.rs` files built `$TMPDIR/adjcli_<tag>_<pid>`, deleted
  whatever was already there with `remove_dir_all`, then created it. That path
  is predictable, so a pre-created symlink on a shared temp dir could redirect
  the delete and the writes. Tests with the same tag in one process also shared
  a directory. The helper now lives once in `tests/common/scratch.rs` and
  returns a `ScratchDir`: a `tempfile` directory with a random name, created
  exclusively, removed on drop, and derefing to `Path`. Assertions and
  program text are unchanged; only the helper and its imports moved. `tempfile = "3"` is added as a dev-dependency; the version is
  already in the workspace `Cargo.lock`, so no new crate is downloaded.

