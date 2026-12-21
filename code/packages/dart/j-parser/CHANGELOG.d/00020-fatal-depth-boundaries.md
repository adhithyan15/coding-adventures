## Unreleased

- The measured depth boundaries are now 31 paren levels (32 trips), 62
  chain terms (63 trips) and 60 train teeth (61 trips). Each is one
  less than before and one less than the Rust reference's 32, 63 and
  61. The shared Dart `GrammarParser` now makes a depth refusal fatal
  (#22210).
  - At each boundary, the parser probes a verb rule one rule deeper
    than the reading that wins, at a token that can never start it.
  - That refusal used to be backtracked past (the cap failed open),
    which is why the old measurement matched the reference. It now
    fails the parse.
  - The Rust engine answers a probe it can prove fails (a FIRST-set
    miss) without refusing, so the reference keeps its numbers.
  - The Rust tests are unchanged; the cross-port follow-up is tracked
    in #22210. `maxRuleDepth` stays 70.
  - Exact parity with the reference is expected to come back with the
    follow-up to #22210 that ports Rust's `provable_answer_at_cap` to the
    Dart engine. At the cap, that check answers what it can without going
    deeper, instead of refusing: a memo hit, left recursion in progress,
    or a probe that provably fails (a FIRST-set miss). The re-pinned
    numbers here then move back to the reference's.
