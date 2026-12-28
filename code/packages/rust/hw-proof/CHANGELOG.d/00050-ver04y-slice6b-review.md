### Changed (VER04y slice 6b review)

- `Failure::Disagreement`: in a `refine` build, two readings of one obligation that differ are a
  kind of their own (code and message as before).
- A conjunct list that names a conjunct of another obligation reads as violated (fail closed).
