### Fail closed: the output-directory check, engine errors and the manifest

- `bench.sh` no longer asks git whether the output directory is in a
  repository: any git error read as "no". It walks the physical parents and
  refuses a `.git` entry of any kind, checks before it creates anything, and
  refuses an empty, `-`-leading or newline-holding argument, a `..` after a
  missing directory, and a result file that is a link or has a second name.
  `tests/bench_sh.rs` covers it.
- The RE2 shim catches every C++ exception and returns -1, which fails the
  call. The object is then neither used nor freed: RE2 can be left locked. An RE2
  that failed to build is reported, not passed over.
- H2 counts a pattern on which PCRE2 failed as
  `not_screened_engine_error`, not as screened and linear, and a slow pattern
  with a failed SafeX run as `safex_growth_unknown`.
- The PCRE2 match limit is per start position, not per search; the comment,
  README and report say so.
- `required_capabilities.json` names each environment variable.
