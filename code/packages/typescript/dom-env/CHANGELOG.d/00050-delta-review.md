## 0.1.0 - 2026-12-26

### Fixed

- The `textContent` setter reads the root from private fields too, so a
  `getRootNode` defined on an instance no longer bypasses `maxNodes` or
  `maxTreeBytes` (CWE-693).
- Jumping between distant `childNodes[i]` of an unchanged list builds a
  snapshot instead of walking each time (CWE-407).
- A meter can no longer change anything while it runs (CWE-367).
