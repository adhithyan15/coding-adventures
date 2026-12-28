---
category: Testing & coverage
---

# A panel report must retain every fixture source identity

When a fixed panel includes train, validation, and test fixtures, preserve the
source identity for all returned fixtures in manifest order. Reporting only
the training subset makes the result incomplete and prevents a consumer from
checking which held-out synthetic inputs were included.
