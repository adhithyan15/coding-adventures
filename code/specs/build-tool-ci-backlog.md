# Build-tool CI backlog

- [ ] Add selective native CI checks for the remaining supported build-tool
  ports (C#, F#, Elixir, Haskell, Lua, Perl, Python, Ruby, Rust, Swift, and
  TypeScript) when each lane has a stable CI toolchain and test command. Each
  port should get its own `ci-gates.json` selector, run on its source plus the
  shared build-tool fixture/spec changes, and verify its selected/skipped
  outcome. Keep the Go implementation as the required repository builder.

- [ ] Before pushing changes to metadata-consumer CI wiring, run the full `python3 -m unittest discover -s code/scripts/tests -p 'test_ci_metadata_consumer_split.py'` suite; focused checks do not cover every workflow assertion.

- [ ] [VER-CI-NN49-DIRECT-INPUTS](VER-BACKLOG.md): keep prerequisite-closed
  BUILD scheduling but select optional neural-framework conformance from
  direct source, fixture, script, and workflow impact. A C++ graph-only change
  historically selected NN49 through the `c/iso-harness` prerequisite closure.
  The reviewed warehouse selector branch has normal validated graph-negative and
  direct-input positive plans; C++ graph release still needs a current-main
  restack and duplicate VER row reconciliation.
