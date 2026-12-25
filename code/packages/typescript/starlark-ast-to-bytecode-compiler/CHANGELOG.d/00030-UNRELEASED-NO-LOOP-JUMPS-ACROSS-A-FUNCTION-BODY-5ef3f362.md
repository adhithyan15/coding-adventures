## Unreleased - no loop jumps across a function body

### Security

- `break` and `continue` in a `def` or lambda body used the loops around it and
  patched or jumped to unrelated offsets (CWE-691). Outside a loop of its own
  they are now a `SyntaxError`.
