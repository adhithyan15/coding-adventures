## [0.6.0] - Move the command line to test-bootstrap-cli (VER38 9.4, P24)

**Breaking.** This package is now a library only.

- Removed: the `test-bootstrap` bin (`bin/cli.mjs`), the private argument parser
  (`src/cli_builder.ts`), its spec (`src/cli_spec.ts`; both files remain, empty,
  because the Kiln pilot names their build outputs), and their exports
  `Parser`, `ParseErrors`, `HelpGenerator`, `testBootstrapCliSpec` and related
  types. The command is now `typescript/test-bootstrap-cli`, built on
  `typescript/cli-builder`. The bin name is unchanged.
- `BUILD` runs the self-corpus and its sabotage check through
  `tests/self_corpus.mjs`, so the harness is still judged by its own build.
- The command's tests moved with it. The parser's edge tests left with the
  parser, which `cli-builder-test-cli` covers for the real one.
