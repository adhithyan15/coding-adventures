- SCOPE, stated because the doc previously implied more: the refusal covers
  only positions the schema DECLARES. `Any` and `allow_unknown_fields`
  positions are not refused, because `smart_home.command`, `pair_bridge` and
  `complete_pairing` all carry an `Any` argument bag and all three ship on the
  model surface -- refusing them would trade a hole for an outage. A handler
  that reaches into an `Any` bag for an identity is covered by neither half.
  Nothing in the shipped catalog does that; the gap is in the control.

