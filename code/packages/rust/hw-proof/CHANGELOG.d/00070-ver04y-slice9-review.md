### Added (VER04y slice 9 review, #21625)

- `TransitionSystem::certificate_in_transit`: a system may see, and alter, the DRAT text of the
  `refine` obligation's main solve on its way to the checkers. The default leaves it alone, so no row changes; the
  checkers hold the text against the same CNF, so an altered one can only be refused.
- `tests/flipped_literal.rs`: a real certificate with one literal negated is `HW04` from
  `solve::judge` (VER04y 14).
