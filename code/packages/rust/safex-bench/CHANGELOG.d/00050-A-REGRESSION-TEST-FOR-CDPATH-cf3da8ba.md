### A regression test that `CDPATH` cannot choose the output directory

- `tests/bench_sh.rs` runs `bench.sh` with a decoy `CDPATH`, inside and outside
  a repository.
