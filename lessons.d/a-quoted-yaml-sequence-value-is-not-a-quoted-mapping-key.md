---
category: Testing & coverage
---

# A quoted YAML sequence value is not a quoted mapping key

The first fail-closed action-identity checker rejected any line beginning with
`- "`, intending to reject quoted YAML mapping keys. The real workflow's path
filters are quoted sequence values, so it rejected legitimate data before
checking an action. Require the closing quote and mapping colon when recognizing
a quoted key; retain quoted sequence/scalar positives alongside quoted/encoded
`uses` negatives. A bounded grammar still needs tests for the existing document.
