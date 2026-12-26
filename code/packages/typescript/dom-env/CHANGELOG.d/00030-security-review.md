## 0.1.0 - 2026-12-26

### Fixed

- `childNodes[i]` keeps a cursor instead of rebuilding an array after every
  change, so removing by index in a loop is linear (CWE-407).
- A moved subtree is not measured again unless it goes deeper and has changed
  (CWE-407).
- A `class` split is forgotten when `class` is set or removed, and a value over
  4 KiB is never kept (CWE-770).
- Limits read private fields only: a `getRootNode` or `firstElementChild`
  defined on an instance no longer bypasses them (CWE-693).
- Writing to a live list throws fixed text that does not quote the key
  (CWE-117).
