# Changelog

## Unreleased

- Add `AcquireWithReceipt` for exact evidence of handle transfer and one
  attempted pre-return cleanup close, while preserving the primary error.
- Add a copy-safe LevelDB directory lease backed by Linux open-file-description locks.
- Fail closed on platforms without the supported lock backend.
