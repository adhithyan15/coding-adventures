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
