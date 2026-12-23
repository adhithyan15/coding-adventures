## Unreleased — Remove catastrophic backtracking from token patterns

### Security

- C# interpolated string patterns drop the redundant `\}\}` alternative,
  which the character class already matched one brace at a time. The same
  strings are accepted, without exponential backtracking (CWE-1333).

