# Evaluate exact one-atom look windows directly

- Recognize only an entire `Char`/`Class`, `Match` window and test its adjacent
  scalar directly; all other code retains the existing interpreter.
- Preserve direction, negation, line boundaries, and the exact charge sequence,
  including failures and missing input. Existing workspace remains admitted.
- Compare direct and general paths across ASCII/Unicode, CRLF, both directions,
  both signs, mixed window calls and budget cutoffs. No timing test gate.
