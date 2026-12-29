- **Device categories and target grammars** (issue 24092). The pair table had
  drifted and also lacked `rand`, `thread` and `ui`; it now holds all 36 pairs,
  and a bad device or `web-storage:` target rejects the manifest.
