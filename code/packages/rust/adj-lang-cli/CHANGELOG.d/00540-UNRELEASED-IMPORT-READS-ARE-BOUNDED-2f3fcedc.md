## [Unreleased] - import reads are bounded and regular-file only

- `FsProvider::load` (used by `adj-lang-cli`, `adj-verify` and
  `adj-formula-audit`) reads through `bounded-source-file`: regular files only,
  checked on the opened handle, at most `MAX_IMPORT_BYTES` (8 MiB). A FIFO
  import used to block forever and a huge one was read in full.

