### ADJ-CONSENSUS: several rulebooks must agree (design)

- Add the approved, not yet implemented design for a `consensus` query that evaluates isolated rulebook packages over the same case and answers only when they agree (unanimous by default, strict-majority quorum when written).
- Record that it must not ship before `adj-verify` checks defeat.
- Spec only. No code and no new per-PR check.
