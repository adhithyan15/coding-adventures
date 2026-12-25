---
category: CI & GitHub Actions
---

# A shared roll-up fixture must populate every newer gate input

A CI test module can execute the real shared detect or roll-up shell without
being the gate that introduced the latest selector. Its fixtures still need
the newer selector/result pair and emitted detect output. Otherwise Bash
`set -u` fails before the older gate's cases run, or the detect guard rejects a
missing output even when the plan correctly marks SafeX false.

When a shared shell contract gains an input, search for every test that extracts
and runs that shell, then give each valid baseline the explicit unselected
value (`false:skipped` and output `false`). Keep negative cases intentionally
missing or malformed and keep production defaults fail-closed.
