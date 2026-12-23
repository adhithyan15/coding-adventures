## Unreleased — Remove catastrophic backtracking from token patterns

### Security

- Triple-quoted string patterns no longer match a newline in two ways
  (`[^"\\\n]` now excludes it, leaving the explicit `\n` branch). The same
  strings and match lengths are accepted; an unterminated literal is now
  rejected in linear time instead of exponential time (CWE-1333).
- Removed overlapping repetitions in some number or line patterns that caused
  polynomial backtracking. The accepted strings are unchanged.

