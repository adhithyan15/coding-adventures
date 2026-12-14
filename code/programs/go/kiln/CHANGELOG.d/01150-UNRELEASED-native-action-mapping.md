# Unreleased — Native builtin action mapping

- Add the internal pure `nativeaction.MapNativeAction` mapper from completed
  native capture values to KILN02 semantics-version-3 build/test action keys.
  The mapper admits builtin-only plans and binds selected phase inputs,
  run-sensitive cwd/argv identities, runner and frozen BUILD identities, and
  retained original test products. Tool-bearing plans are refused; empty tool
  declarations do not claim ambient-tool closure.
- Keep the mapping as audit data. It adds no CLI option, receipt field,
  snapshot-digest substitution, cache lookup/restore/skip authority, package
  consumer, site/Warrant integration, or all-host qualification.
