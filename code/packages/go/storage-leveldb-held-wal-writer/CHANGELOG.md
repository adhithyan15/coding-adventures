# Changelog

## Unreleased

- Add a single-WAL writer that recovers its append point, serializes durable batches, and publishes acknowledged values to readers.
- Add `LastSequence` for the acknowledged publication high-water.
