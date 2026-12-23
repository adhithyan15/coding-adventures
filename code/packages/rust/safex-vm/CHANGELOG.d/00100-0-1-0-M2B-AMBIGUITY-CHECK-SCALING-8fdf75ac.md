## 0.1.0: M2b, ambiguity-check scaling

- The check walks a copy of the program in which the literal branches of each
  choice share a trie. Equal keywords are not merged, so duplicates are still
  found. Branch pairs are started only when their first characters overlap or
  both can match nothing.
- `one of` lists of 400 four-letter and 5,000 mixed-length keywords now
  compile under the default budgets; 400 used to be refused (`SFX-LIM-007`).
- **Default change:** `max_instructions` 8,192 → 65,536, which 5,000 keywords
  need.
- Smaller stored states, no cache for two single characters, one cached
  closure where no position test is met, and no spare vector capacity: a
  65,533-character literal still checks within 64 MiB.
- The witness replay charges its per-position memory once, not per position.
- Brute-force comparison over 20,000 keyword-list patterns, and two more
  broken checkers it must catch.
- Spec (SAFEX20 §7.4 and §9, SAFEX21 §4.1): the budgets list includes
  `max_ambiguity_check_bytes`.
