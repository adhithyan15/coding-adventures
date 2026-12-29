## [Unreleased] - Device detectors: reflection on process modules (#24092)

### Fixed
- `__dict__` and `__getattribute__` on a process or device module, by attribute
  or `getattr`, are UNRESOLVED.
- So is a `globals()` or `locals()` subscript naming an imported one, or with a
  computed key.
- `vars()` with no argument is treated as `locals()`.
