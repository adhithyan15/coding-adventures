# Changelog

## Unreleased

- Compose the full bounded contiguous merge schedule using the one-batch
  executor, with aggregate admission, temporary ownership receipts, and exact
  original input retirement identities for later publication acknowledgment.
- Preserve failed run-open handle-close refusals exactly once in flattened
  multi-pass cleanup evidence.
