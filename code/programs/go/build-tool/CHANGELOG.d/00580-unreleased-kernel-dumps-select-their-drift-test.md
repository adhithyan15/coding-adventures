## [Unreleased] - a kernel dump edit runs its drift test (UI97 brick 3, #24020)

- `rust/mosaic-kit-dump` is a repository input consumer of
  `code/programs/go/mosaicbook-server/kernel/`: the committed dumps live outside
  that crate, and its drift test must run when only they change.
