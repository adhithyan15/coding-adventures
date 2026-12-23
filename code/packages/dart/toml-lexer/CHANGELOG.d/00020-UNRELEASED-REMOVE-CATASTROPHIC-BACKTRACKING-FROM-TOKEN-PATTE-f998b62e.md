## Unreleased — Remove catastrophic backtracking from token patterns

### Security

- Triple-quoted string patterns no longer match a newline in two ways
  (`[^"\\\n]` now excludes it, leaving the explicit `\n` branch). The same
  strings and match lengths are accepted; an unterminated literal is now
  rejected in linear time instead of exponential time (CWE-1333).
- The stale checked-in copy of `ML_BASIC_STRING` matched a newline in two
  ways, so an unterminated multi-line string took exponential time (CWE-1333).
  The class now excludes the newline; accepted strings are unchanged.

