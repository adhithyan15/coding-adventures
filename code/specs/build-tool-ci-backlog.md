# Build-tool CI backlog

- [ ] Add selective native CI checks for the remaining supported build-tool
  ports (C#, F#, Elixir, Haskell, Lua, Perl, Python, Ruby, Rust, Swift, and
  TypeScript) when each lane has a stable CI toolchain and test command. Each
  port should get its own `ci-gates.json` selector, run on its source plus the
  shared build-tool fixture/spec changes only when that port's CI lane is
  explicitly opted in, and verify its selected/skipped outcome. Keep the Go
  implementation as the required repository builder.

- [x] Keep optional Java, Kotlin, and Dart conformance steps tied to direct
  port-source diffs. A new package can regenerate the shared source-input
  boundary and put those ports in the affected package closure without
  changing any port source. Before pushing such a PR, inspect the Go build
  tool's emitted plan for the complete staged diff, including generated files;
  a selector unit test with an empty affected closure is insufficient. The
  registry now drops the three optional steps' package clauses and tests the
  shared-boundary case with all three packages affected.

- [ ] Before pushing changes to metadata-consumer CI wiring, run the full `python3 -m unittest discover -s code/scripts/tests -p 'test_ci_metadata_consumer_split.py'` suite; focused checks do not cover every workflow assertion.
