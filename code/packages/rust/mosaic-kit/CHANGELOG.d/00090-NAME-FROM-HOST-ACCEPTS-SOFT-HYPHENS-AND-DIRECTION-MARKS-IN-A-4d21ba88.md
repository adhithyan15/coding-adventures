### `name_from_host` accepts soft hyphens and direction marks in any script again

- A removed character between plain letters (Cyrillic, Greek, Arabic, Hebrew
  and so on) no longer refuses the name; only removals that would form a flag,
  emoji, Korean syllable, conjunct or prepended grapheme do. Run any deny-list
  on the resulting name.
- Out of memory is reported as `TooLong { limit: 0 }` until `TextError` gets a
  variant. Callers must not retry by truncating.
