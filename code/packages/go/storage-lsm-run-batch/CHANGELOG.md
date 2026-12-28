# Changelog

## Unreleased

- Added one-batch, bounded ordered-run merging with verified input EOF,
  deterministic cleanup, and exact output ownership handling.
- Preserve failed Store.Open handle-close refusals in the batch cleanup receipt
  before sweeping readers acquired earlier in the batch.
