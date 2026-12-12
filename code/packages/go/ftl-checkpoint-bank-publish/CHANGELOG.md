# Changelog

## Unreleased

- Added full-bank erased-state preflight and ordered checkpoint publication with durable-prefix receipts.
- Added guarded programming for successor checkpoints while retaining the same preflight and receipt behavior.
- Added `PublishFramedSuccessor` for caller-validated checkpoint bytes with a mixed-sequence-bound authority.
