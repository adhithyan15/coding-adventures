## Unreleased

- The measured depth boundaries are now 46 paren levels (47 trips) and
  93 chain terms (94 trips), one less than before and one less than
  the Rust reference's 47 and 94. The shared Dart `GrammarParser` now
  makes a depth refusal fatal (#22210).
  - At the boundary, the parser probes `function_atom` one rule
    deeper than the reading that wins, at a closing `)` or newline
    where it can never start.
  - That refusal used to be backtracked past (the cap failed open),
    which is why the old measurement matched the reference. It now
    fails the parse.
  - The Rust engine answers a probe it can prove fails (a FIRST-set
    miss) without refusing, so the reference keeps 47 and 94.
  - The Rust tests are unchanged; the cross-port follow-up is tracked
    in #22210. `maxRuleDepth` stays 100.
  - Exact parity with the reference is expected to come back with the
    follow-up to #22210 that ports Rust's `provable_answer_at_cap` to the
    Dart engine. At the cap, that check answers what it can without going
    deeper, instead of refusing: a memo hit, left recursion in progress,
    or a probe that provably fails (a FIRST-set miss). The re-pinned
    numbers here then move back to the reference's.
