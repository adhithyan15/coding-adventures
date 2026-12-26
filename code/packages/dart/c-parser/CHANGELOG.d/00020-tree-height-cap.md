## Unreleased

- `maxRuleDepth` is now 358 (was 128, the reference's value). The
  shared Dart `GrammarParser` now bounds the height of the returned
  tree by the same cap, not only the rules open at once (#22210). The
  C grammar parses each parenthesised operand speculatively at a
  shallow depth and replays it from the packrat memo at a deeper
  level, so the descent stayed under 128 rules while 21 nested
  parentheses built a 358-node tree. At 128, only 6 levels parsed
  under the new engine.
  358 is the smallest cap at which 21 levels parse again, so the
  measured boundary (21 parses, 22 is refused) is unchanged; 22 levels
  build a 374-node tree and are refused by the height check. The
  stack is still bounded by the engine's fixed frame limit: even at
  the engine's 1,024 ceiling this grammar stops at 60 levels.
- This diverges from the Rust reference, which keeps 128 and does
  not bound tree height. The Rust port of the same fix is tracked in
  #22210.
