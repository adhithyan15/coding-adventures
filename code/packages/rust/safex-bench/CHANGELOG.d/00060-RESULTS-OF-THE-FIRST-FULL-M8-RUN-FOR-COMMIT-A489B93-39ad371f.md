### Results of the first full M8 run, for commit a489b93

- `results/m8-a489b93/` holds the aggregate outputs of `sh bench.sh full` on
  a 4-vCPU KVM Xeon @ 2.10GHz (Rust 1.100.0, PCRE2 10.42, RE2 20230301), plus
  two `run --full --only h1` repeats, with a summary in its `README.md`.
- H1: the SafeX/PikeVM median over all searches was 2.154, 2.070 and 2.147,
  so the 1.5 bar is not met. H2: 0 bound violations in 14.8 M runs. H4:
  per-format Wilson intervals.
- No raw corpus pattern is committed: `candidates.jsonl` and the corpora stay
  outside the repository, and every committed string was checked against the
  corpus.
