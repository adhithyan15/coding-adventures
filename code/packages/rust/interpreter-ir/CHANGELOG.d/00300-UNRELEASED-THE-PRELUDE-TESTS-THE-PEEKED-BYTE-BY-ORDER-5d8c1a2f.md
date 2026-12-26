## Unreleased — the prelude tests its peeked byte by order

`__prelude_next_byte` and `__prelude_input_more` ask `peek > 0` / `peek <= 0` instead of `!=` / `==`. Same results (the global holds `0..=256`), and compiled tiers can take them: equality observes a loaded global's kind, which they do not know.
