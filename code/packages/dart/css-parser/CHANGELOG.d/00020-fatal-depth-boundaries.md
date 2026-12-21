## Unreleased

- Two measured depth boundaries moved one level earlier: qualified
  rules are now 32/33 (were 33/34) and `@supports` parens 54/55 (were
  55/56). At-rule 39/40, `calc()` 79/80 and `:not()` 81/82 are
  unchanged. The shared Dart `GrammarParser` now makes a depth refusal
  fatal (#22210).
  - At those two boundaries the parser probes `function_call` at a `;`
    or `function_in_prelude` at a `:`, one rule deeper than the
    reading that wins, where neither can start.
  - That refusal used to be backtracked past (the cap failed open),
    which is why the old measurement matched the reference. It now
    fails the parse.
  - The Rust engine answers a probe it can prove fails (a FIRST-set
    miss) without refusing, so the reference's numbers are 33/34 and
    55/56. They appear only in the Rust crate's doc comment; its tests
    do not pin them. The Rust crate is unchanged, and the cross-port
    follow-up is tracked in #22210. `maxRuleDepth` stays 170.
  - Exact parity with the reference is expected to come back with the
    follow-up to #22210 that ports Rust's `provable_answer_at_cap` to the
    Dart engine. At the cap, that check answers what it can without going
    deeper, instead of refusing: a memo hit, left recursion in progress,
    or a probe that provably fails (a FIRST-set miss). The re-pinned
    numbers here then move back to the reference's.
