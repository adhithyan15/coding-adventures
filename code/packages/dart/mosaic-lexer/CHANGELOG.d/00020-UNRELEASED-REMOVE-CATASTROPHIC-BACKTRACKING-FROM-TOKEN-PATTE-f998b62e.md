## Unreleased — Remove catastrophic backtracking from token patterns

### Security

- Removed overlapping repetitions in some number or line patterns that caused
  polynomial backtracking. The accepted strings are unchanged.

