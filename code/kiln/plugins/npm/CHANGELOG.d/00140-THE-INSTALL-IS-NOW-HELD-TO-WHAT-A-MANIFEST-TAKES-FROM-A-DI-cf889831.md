- The install is now held to what a manifest takes from a directory (CWE-427,
  #22955). In the lockfile, each `file:` dependency is exactly a link under its
  own name, and no other entry, at any depth or in any letter case, is installed
  under that name; any other link is refused. The manifest is also refused when
  it has a field not on the pack's list (`acceptDependencies` among them), a
  dependency name or override key that is not lower-case ASCII, a name that
  `dependencies` and `devDependencies` take from two places, or a `file:`
  dependency that `optionalDependencies`, `peerDependencies` or `overrides`
  gives another spec. Both `Expand` and `LocalDependencies` refuse these; only
  `Expand` reads lockfiles. The diagnostics added or changed here do not repeat
  names or specs (CWE-117).
