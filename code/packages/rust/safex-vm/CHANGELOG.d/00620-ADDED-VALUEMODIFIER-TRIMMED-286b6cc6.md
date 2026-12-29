### Added — `ValueModifier::Trimmed`

A capture marked `Trimmed` is no longer refused with `SFX-M1-001`. It matches as
before; the value handed back by `find`, `find_all` and `replace` leaves out
leading, then trailing, ASCII whitespace (U+0009 to U+000D, U+0020). An
all-whitespace capture is empty at its raw end.

- Each character read while trimming is a metered step charged before the read,
  and each trimmed capture adds one to the weighted size. `is_match` reads no
  capture and trims nothing, except under `each line`, where the trimming of the
  line it stops on is still done.
- The ambiguity check is unchanged and compares raw spans, so it may refuse a
  pattern whose values would agree. It never accepts more than before.
- `the same text as` compares raw text.
- `leftmost-first` refuses the modifier (`SFX-IR-007`).
