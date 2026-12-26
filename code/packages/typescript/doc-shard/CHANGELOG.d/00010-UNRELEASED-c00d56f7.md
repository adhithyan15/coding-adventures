## Unreleased

- New package (REPO01 1a). The Markdown document sharder moved here from
  `human-language-data`, where it had grown into repository-wide
  infrastructure: 120 of its 171 registered documents are outside the
  curriculum. Behaviour, messages and shard names are unchanged; the move was
  checked by comparing the old and new CLIs on every registered document.
- File access is injected. The library takes a `DocShardFiles` port and never
  imports `node:fs`; `nodeDocShardFiles` (the `./node` subpath) is the real
  binding, and the CLI (the `./cli` subpath) is the only module that touches
  the process. `scopeDocShardFiles` and `scopeForPlan` narrow a port to one
  document's file and `.d/` directory, and the CLI narrows it per document.
  The port is a hand-written interim bridge until the TypeScript capability
  generator emits write, list, create and delete interfaces.
- `runDocShardCli` takes its arguments, repository root, port and output
  streams as one `host` parameter.
- Tests run on `node:test` through `@coding-adventures/test-bootstrap`. New
  ones cover the port, its scoping, every errno the library distinguishes,
  and the CLI against a throwaway repository root, with a negative control
  for each check it makes.
- Not published. Publishing waits for the REPO01 1b validation campaign and
  the VER31 release gate.
