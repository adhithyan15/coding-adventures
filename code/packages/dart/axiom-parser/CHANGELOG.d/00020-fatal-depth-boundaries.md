## Unreleased

- The measured depth boundaries are now parens 12/13, nested calls
  12/13, unary chain 128/129 and power 64/65. They were 13/14, 13/14,
  130/131 and 65/66, the same as the Rust reference's. The shared
  Dart `GrammarParser` now makes a depth refusal fatal (#22210).
  - At the boundary, the parser probes `atom` (at a closing `)` or at
    the end of input) or `list_literal` (at the end of a unary chain)
    deeper than the reading that wins, where neither can start.
  - That refusal used to be backtracked past (the cap failed open),
    which is why the old measurement matched the reference. It now
    fails the parse.
  - The Rust engine answers a probe it can prove fails (a FIRST-set
    miss) without refusing, so the reference keeps its numbers.
  - The Rust tests are unchanged; the cross-port follow-up is tracked
    in #22210. `maxRuleDepth` stays 140.
  - Exact parity with the reference is expected to come back with the
    follow-up to #22210 that ports Rust's `provable_answer_at_cap` to the
    Dart engine. At the cap, that check answers what it can without going
    deeper, instead of refusing: a memo hit, left recursion in progress,
    or a probe that provably fails (a FIRST-set miss). The re-pinned
    numbers here then move back to the reference's.
