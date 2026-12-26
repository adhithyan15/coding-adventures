- Normalization strips every non-alphanumeric, not just `_` and `-`. Value keys
  are arbitrary JSON strings, so `"agent id"`, `"agent.id"` and a zero-width
  space inside `"agent\u200b_id"` all reached the handler. A non-ASCII key in
  an undescribed position is refused outright rather than folded, because
  chasing homoglyphs is a losing game.
