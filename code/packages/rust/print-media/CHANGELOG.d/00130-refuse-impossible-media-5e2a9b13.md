### Security

- A continuous roll must have `min > top + bottom` (so at least 1).
- A `MediaName` may not begin with `.` or `-`.
- `ResolvedMedia::validate` refuses dot geometry that is not on the medium;
  whoever constructs one must call it.

### Changed

- `Hmm::to_px` returns `Result` and refuses a `dpi` of 0, as `from_px` does.
- `MediaError` gains `OutsideMedium`.
