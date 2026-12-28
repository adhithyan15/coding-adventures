### [Unreleased] `sort -o FILE` keeps FILE when an input fails (#23996)

#### Fixed

- `sort` no longer writes anything, to `-o FILE` or to standard output, unless
  every input was read. Before, `sort -o data data missing` (or an unreadable
  standard input) replaced `data` with a sort of whatever was left. It now
  names each failed input on standard error and exits 1, with `FILE` not
  opened.
- An output that cannot be written is reported as `sort: FILE: reason` with
  exit status 1, instead of an uncaught exception.
- File names and reasons in `sort`'s error messages have control characters
  escaped.

#### Changed

- With one input unreadable, `sort` used to print the sorted remainder. It now
  prints nothing, as GNU `sort` does.
- `runSort` requires the two file operations it needs (`SortFiles`), with no
  default; `run` passes it the real ones, `nodeSortFiles` in `node-io.ts`.
