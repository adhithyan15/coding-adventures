### A poisoned re-ranking or dear items cannot block the rest

#### Fixed

- A policy that panicked every time it re-ranked one item made every `first`
  panic. After two attempts the item is now put behind the others and named by
  `ReadyIndex::stuck`.
- Over-budget items ahead in rank order used up `max_scan` and could starve an
  item in a wholly affordable cost bucket for ever. They are now counted apart
  and only the partly affordable bucket is left out.

#### Changed

- The operation counter exists only in the crate's own test builds.
