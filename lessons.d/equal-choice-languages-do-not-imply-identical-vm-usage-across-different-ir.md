---
category: Testing & coverage
---

# Equal choice languages do not imply identical VM usage across different IR shapes

The first Pomsky common-choice test compared exact Usage with an independently
built semantic IR that omitted source grouping wrappers. The frontend retained
those wrappers and their spans. Different structure changed trie eligibility
and emitted program/workspace size, so equal Boolean/full-span behavior did not
imply equal Usage. The checked VM correctly retained both programs' costs.

Keep source/IR shapes and resource checks intact. Compare finite reference/model
evidence on its stated Boolean/full-span contract. Test exact resource/error
prefixes separately with an independently authored fixed IR structure. Do not
rewrite production IR or remove charges to satisfy an unproved cost equivalence.

