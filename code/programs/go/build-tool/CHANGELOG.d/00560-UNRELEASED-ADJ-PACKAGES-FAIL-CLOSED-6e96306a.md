## Unreleased - ADJ packages the tool would miss, mis-order or under-hash now fail closed or are hashed

- Every `adj-package.json` must belong to a package the tool builds. One below a
  skipped directory, a `packages`/`programs` segment, another package, a
  directory with no BUILD file or outside `code/packages/adj`, or a symbolic
  link in that tree, stops the run with `ADJ_PACKAGE_UNBUILDABLE`.
- A misspelled or missing `# build-tool: deps=` entry of an ADJ package stops
  the run with `ADJ_DEPENDENCY_INVALID`. `rust/adj-lang-cli` is required, and so
  is every `adj-package.json` dependency.
- An ADJ package's hash covers every file but its root README and changelogs,
  plus everything the manifest lists, so an edited golden file is rebuilt.
