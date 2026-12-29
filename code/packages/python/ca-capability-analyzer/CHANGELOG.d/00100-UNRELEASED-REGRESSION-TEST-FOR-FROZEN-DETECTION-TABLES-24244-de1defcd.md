## [Unreleased] - Regression test for frozen detection tables (#24244)

### Added
- A test that walks every module's globals and fails on any mutable table. The
  tables were already `frozenset`, tuple or `MappingProxyType`; no behaviour
  changes.
