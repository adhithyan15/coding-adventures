# Changelog

## Unreleased

- Add bounded, detached decoding of one LevelDB WriteBatch record.
- Add whole-batch encoding with checked preflight and canonical field lengths.
- Add `EncodeBounded` for canonical records constrained by a complete byte cap.
