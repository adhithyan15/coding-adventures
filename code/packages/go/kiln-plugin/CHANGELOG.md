# Changelog

## Unreleased

- First slice of the plugin boundary: `Pack`, `Action`, `Verdict` and the neutral
  `tools`, `tool roots` and `dependency roots` fields (KILN22 section 3).
- `Reader.List` with entry kinds, `Action.Reports`, `Result.Reports`, and
  `Judge` now takes the `Reader`, so a pack can check the sources it judged
  (VER38 section 9.2).
