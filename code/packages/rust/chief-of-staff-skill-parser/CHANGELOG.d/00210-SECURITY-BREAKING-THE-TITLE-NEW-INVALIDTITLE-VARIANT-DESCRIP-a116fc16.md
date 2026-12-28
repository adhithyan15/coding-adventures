- **Security, breaking:** the title (new `InvalidTitle` variant), description
  and justifications may not hold control, bidi, zero-width-space or tag
  characters, and a justification needs 10 visible characters.
  `SkillParseError` is now `#[non_exhaustive]`.
