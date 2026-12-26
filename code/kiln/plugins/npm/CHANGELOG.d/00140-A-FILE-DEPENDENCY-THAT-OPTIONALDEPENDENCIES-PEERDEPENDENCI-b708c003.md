- A `file:` dependency that `optionalDependencies`, `peerDependencies` or
  `overrides` (at any depth) gives another spec is now refused, by `Expand` and
  by `LocalDependencies` (CWE-427, #22955). npm could install a registry package
  in place of the sibling the `file:` line names. The diagnostic names the field
  and nothing the manifest wrote.
