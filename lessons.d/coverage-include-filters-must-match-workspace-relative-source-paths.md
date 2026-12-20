---
category: Testing & coverage
---

# Coverage include filters must match workspace-relative source paths

Linux CI passed all native Rust numerical tests and the checkpoint/resume
example, then tarpaulin failed with "No coverage results collected". The
library-only filter `*/neural-framework/src/*` required a parent directory that
does not exist after tarpaulin strips Cargo's workspace root.

Tarpaulin 0.37.2 resolves include paths relative to `metadata.workspace_root`:
here `code/packages/rust`, so the source is `neural-framework/src/lib.rs`.
Use `neural-framework/src/*`, retain integration tests and the 95% threshold,
and regression-test that library sources match while dependencies/tests do not.
Check the tool's path normalization, not just whether a flag exists. Windows
LLVM coverage evidence does not replace the actual Linux tarpaulin CI run.

For coverage.py, `--source` accepts an importable module name or a directory,
not a Python filename. A focused installed-context run passed its tests but
collected no data when given the `.py` path. Rerun with the imported module
name and inspect the coverage report before claiming measured coverage.
This also applies to a single new byte reader: a passing fixture suite plus a
no-data warning is not a coverage result. Correct the selector and retain the
failed invocation separately from the measured rerun.
