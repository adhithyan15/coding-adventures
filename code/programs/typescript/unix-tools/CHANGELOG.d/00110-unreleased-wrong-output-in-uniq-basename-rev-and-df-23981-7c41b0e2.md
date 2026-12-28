### [Unreleased] Wrong output in `uniq`, `basename`, `rev` and `df` (#23981)

#### Fixed

- `uniq` without `-w` kept only the first line of the whole input, losing the
  rest. It now keeps one line for each run of equal adjacent lines. Empty input
  gives empty output, not a blank line.
- `basename NAME SUFFIX` printed both operands; it now removes the suffix
  (unless it is the whole name). A third operand without `-a` or `-s` is an
  error.
- `rev` with no file operand reads standard input. Empty input gives empty
  output.
- `df` with a path that does not exist reports it on standard error and exits 1;
  paths that do exist are still listed.
- `df -T` adds a `Type` column. It is supported on Linux only and is a usage
  error elsewhere, instead of being ignored.
