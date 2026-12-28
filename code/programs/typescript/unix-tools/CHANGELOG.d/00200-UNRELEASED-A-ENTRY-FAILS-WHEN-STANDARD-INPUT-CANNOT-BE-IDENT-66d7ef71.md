### [Unreleased] A `-` entry fails when standard input cannot be identified (#24024)

#### Fixed

- `md5sum -c` and `sha256sum -c`, when `fstat(0)` fails, called a `-` entry
  badly formatted, so a list with one good line besides exited 0 with the
  entry unchecked, and `--status` printed nothing. It is now
  `-: FAILED open or read`, the reason goes to stderr even under `--status`,
  and the run exits 1. The list is still read from the named path.
- `ToolHost.isStandardInput` answers `"yes"`, `"no"` or `"unknown"`.
