## [Unreleased] - an unsupported hypothesis is indeterminate, not determinate

- `differential` no longer reports `Determinate` when nothing supports the
  leader. A hypothesis with no prior, no active contribution and no proof sits
  at the uniform default of 0.5, so `? flu` on a knowledge base that cannot
  conclude `flu` used to be "determinate, posterior 0.5". It is now
  `Indeterminate` with the stable reason `no_support` (exported as
  `NO_SUPPORT_REASON`). This also covers several unsupported hypotheses (no
  longer a tie kickback) and an unsupported 0.5 out-ranking a hypothesis the
  rulebook argues against. Rule: ADJ14, "The decision".

