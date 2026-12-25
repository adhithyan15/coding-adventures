### A prefilter for the H1 PikeVM baseline

- H1's PikeVM baseline now has a prefilter wherever the pattern has usable
  literal prefixes, built as `regex`'s meta engine builds its own (the
  pattern's prefixes under leftmost-first). SafeX is to skip to possible start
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
