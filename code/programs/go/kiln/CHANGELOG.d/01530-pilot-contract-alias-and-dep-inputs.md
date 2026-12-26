- Pilot gate (CWE-178, CWE-59): a head path that a file system could read as a
  marked package's contract path is `judge-path-alias`.
- Pilot core (CWE-22): what a pack adds to a `dep:` action must lie under a
  directory a declared input names. `../tsconfig.base.json` used to admit any
  `../` path.
