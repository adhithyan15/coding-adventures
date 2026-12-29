### Fixed

- **A Starlark BUILD that declares no target no longer runs as shell**
  (#24229). Its package fails with `STARLARK_NO_TARGETS`, the file and the
  reason, through the same paths as `STARLARK_EVAL_FAILED`. The usual cause is
  a rule call whose result is dropped: a rule returns its target, so it must be
  assigned, as in `_targets = [py_library(...)]`.
- A BUILD file is identified as Starlark by any top-level `load(`, `def` or
  known rule call, not only by its first significant line, and also by a
  top-level `_targets =` or a `load(` after a `;`. A UTF-8 byte order
  mark is ignored, and `load (` with a space counts.
- `-consumer-baseline-root` refuses a `.git` that is a link to a `gitdir:`
  file. Only a directory or a regular file is accepted.
