# Build-tool CI backlog

- [ ] Restack optional Java, Kotlin and Dart conformance selectors on current
  main so direct port source paths, not package-closure membership, select
  their steps. Preserve neutral Go conformance and prerequisite-closed BUILD
  scheduling. Require normal complete-tree Java graph negative, direct port
  positives, registry self-change, full Go and global gates before release.
  See [direct-input spec](VER-CI-OPTIONAL-BUILD-TOOL-DIRECT-INPUTS.md) and
  `VER-CI-OPTIONAL-BUILD-TOOL-DIRECT-INPUTS` in the verification backlog.

- [ ] Add selective native CI checks for the remaining supported build-tool
  ports (C#, F#, Elixir, Haskell, Lua, Perl, Python, Ruby, Rust, Swift, and
  TypeScript) when each lane has a stable CI toolchain and test command. Each
  port should get its own `ci-gates.json` selector, run on its source plus the
  shared build-tool fixture/spec changes, and verify its selected/skipped
  outcome. Keep the Go implementation as the required repository builder.

- [ ] Before pushing changes to metadata-consumer CI wiring, run the full `python3 -m unittest discover -s code/scripts/tests -p 'test_ci_metadata_consumer_split.py'` suite; focused checks do not cover every workflow assertion.
