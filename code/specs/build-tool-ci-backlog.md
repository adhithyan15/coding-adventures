# Build-tool CI backlog

- [x] Check the actual Go build-tool plan for the complete staged diff before
  pushing. The C++ graph concurrency change affected `c/iso-harness` through
  dependency closure and accidentally selected the six-language NN49 neural
  conformance job, although no neural or harness source changed. NN49 now
  selects from its direct source, fixture, script, and workflow paths. Its
  regression covers an affected harness with only C++ graph paths changed,
  while direct neural, matrix, harness, and fixture paths still select it.

- [ ] Add selective native CI checks for the remaining supported build-tool
  ports (C#, F#, Elixir, Haskell, Lua, Perl, Python, Ruby, Rust, Swift, and
  TypeScript) when each lane has a stable CI toolchain and test command. Each
  port should get its own `ci-gates.json` selector, run on its source plus the
  shared build-tool fixture/spec changes, and verify its selected/skipped
  outcome. Keep the Go implementation as the required repository builder.

- [ ] Before pushing changes to metadata-consumer CI wiring, run the full `python3 -m unittest discover -s code/scripts/tests -p 'test_ci_metadata_consumer_split.py'` suite; focused checks do not cover every workflow assertion.
