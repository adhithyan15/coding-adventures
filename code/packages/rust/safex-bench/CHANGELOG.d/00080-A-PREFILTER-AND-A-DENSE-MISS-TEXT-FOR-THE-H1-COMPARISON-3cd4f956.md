### A prefilter and a dense miss text for the H1 comparison

- H1's PikeVM baseline now has a prefilter wherever the pattern has usable
  literal prefixes, taken by the same `prefixes()` extraction `regex`'s meta
  engine uses (leftmost-first). The meta engine builds none for anchored
  patterns and runs no engine for pure literals. SafeX is to skip to possible start
  characters, so the comparison should be like for like.
- The results say which baseline was used: `h1.baseline` is
  `regex-pikevm+prefilter`, each workload has `pikevm_prefilter`, and
  `corpus.measured_with_prefilter` counts corpus patterns that had one.
  A report rendered from a result without `baseline` says that it had no
  prefilter. Earlier H1 ratios are not comparable with new ones; the committed
  result files are unchanged.
- The `regex_pikevm` compile time now includes building the prefilter.
- Tests (`smoke.rs`): literal-prefixed workloads get a prefilter and `suffix`
  does not; the report names the baseline.

#### A dense miss text

- `is_match` and `find` are now timed on two texts with no match: the sparse
  one as before, and a dense one of near misses (`dense_miss_text`), built per
  workload. On the sparse text a prefiltered PikeVM only scans, so a ratio
  there compares scanners.
- The judged ratio (`all_searches`, `within_bar`) is now taken over
  `is_match_dense`, `find_dense` and `find_all`. The sparse rows are reported
  unjudged. `h1.headline_texts` records this; earlier headline
  ratios are not comparable.
- Corpus patterns have no dense text and add only `find_all` to the judged
  ratio.
- Tests: every workload's dense text has no match in any engine and is as
  dense in possible starts as the pattern allows, with a sparse control.

#### Review fixes

- A pattern anchored at the start of the text is no longer reported as having
  a prefilter, in `pikevm_prefilter` and `corpus.measured_with_prefilter`:
  the PikeVM never calls it there.
- Each workload has `safex_start_skip`, `null` until SafeX has a
  start-character skip that can be asked about.
- The smoke test pins prefilter presence for all ten workloads.

#### Whole-match prefilters are not judged

- A pattern whose prefilter reports only real matches (`literal`, `keywords`,
  `digits`) has all its rows in the `scan` stratum: the PikeVM only scans on
  any text with no match. The rule is computed from the pattern and applies to
  corpus patterns too.
- Results record `stratum` and `stratum_reason` per workload, and
  `corpus.measured_in_scan_stratum` and `measured_in_headline_stratum`.
- New dependency: `regex-syntax`, already in the lock file, for the literal
  extraction.
- The smoke test pins which workloads are in the scan stratum.

#### Rows are judged one by one

- Each row (one pattern, one operation) records `pikevm_candidates`,
  `pikevm_vm_bytes`, `pikevm_work` (`vm`, `scan` or `idle`) and `judged`. An
  exact prefilter is a `scan`. Otherwise a row is `vm` if the PikeVM steps at
  least half of the text's bytes with its VM (`h1.vm_fraction_threshold`), and
  if not, `scan` with a prefilter and `idle` without one, as for an anchored
  pattern. Only `vm` rows on the dense and hit texts are judged; idle rows have
  their own median, `unjudged_idle`.
- A count of the prefilter's candidates is not enough: many candidates that
  each die a byte later are a scan, and a few that each run long are VM work.
- The verdict stays on the pooled judged median. Workload-only and corpus-only
  medians are published beside it, and `corpus.rows_judged` and
  `rows_dropped_as_scan` and `rows_dropped_as_idle` replace the per-stratum
  pattern counts.
- The `scan` median is replaced by `unjudged_scan` and `unjudged_sparse_vm`.
  Each median says how many rows and patterns it covers.
- Intervals of ratio medians resample whole patterns (a cluster bootstrap).
- `h1.schema` is 2. Reports of earlier result files render as before.
- Each workload has `dense_kind`.
- Classifying a prefilter is no longer inside `Pike::new`, so it is not in the
  timed compile.
