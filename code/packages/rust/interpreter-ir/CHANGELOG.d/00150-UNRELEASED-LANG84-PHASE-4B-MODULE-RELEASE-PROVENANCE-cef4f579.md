## Unreleased (LANG84 phase 4b — module release provenance)

- **`IIRModule::release: Option<String>`** (LANG84 C4.1): the exact
  `releases.csv` ID a release-versioned frontend compiled against, such as
  `Some("5.38.0")` for Perl; `None` for frontends without an inventory and
  for `IIRModule::new`. Backends never read it. It is not part of the binary
  format: `serialise` output is unchanged (still 1.1) and `deserialise`
  returns `None`, which consumers must read as "unknown", never as a
  language's default release.
- Breaking for struct literals: every `IIRModule { .. }` literal in the
  repository now names `release: None`.

