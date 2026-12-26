## Unreleased — #22950 — only a reachable end counts as falling off

- Fix: `MayFallOffEnd` looked at the last instruction alone, so a function
  whose `if` arms both return (leaving an unreachable join label), or with
  statements after a `return`, was refused and ran interpreted. The check now
  follows control from the entry, taking both arms of every branch.
