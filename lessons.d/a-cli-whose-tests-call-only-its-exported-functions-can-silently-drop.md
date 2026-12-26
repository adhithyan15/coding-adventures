---
category: Testing & coverage
---

# A CLI whose tests call only its exported functions can silently drop every operand in main

Twelve `unix-tools` commands read `result.args` where the parser returns
`result.arguments`. Every operand was dropped, while hundreds of tests passed:
they called the exported functions and never `main` (#23043). `tsc` would have
reported it, but nothing ran it and the package lacked `@types/node`.

### What to do

- Run each CLI as a real process at least once, with operands, and assert on
  what they changed.
- Fixing such a bug makes `main` reachable for the first time. Review it as new
  code: here `env` joined its operands into a shell string, and `diff` turned
  out to always print unified output.
