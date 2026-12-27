# Make the language facade capability-inspectable

- Replace the diagnostic-code macro with literal enum, ALL slice and stable
  string match declarations, preserving all identifiers and their order.
- Preserve the public `print` module path with an explicit re-export of the
  pure formatting implementation. Rename the local UpTo inclusion binding
  inside formatting macros; AST fields and emitted text stay compatible.
- Run the capability analyzer before tests in both platform BUILD files.
  No analyzer exemption, stdout permission or dependency grant is added.
- Requalify the changed source and record dependency-analysis coverage before
  releasing the batched correction into the existing language PR.

The corrected source passes the complete BUILD, fmt, all-target Clippy and
non-test library check. Capability analysis covers all 20 package source files;
its five dependency-analysis warnings are recorded explicitly. Independent
review verifies all 59 mappings and formatter equivalence/public paths. The
source-versus-IR comparison covers 264,288 inputs with no differences.
