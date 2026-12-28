### explain reads each class as widely as any engine does

- Security fix (CWE-1333). `^(?:\W|é)*$`, `^(?:[[:alpha:]]|é)*$`,
  `^(?:\w|²)*$`, `^(?:\D|٣)*$` and `^(?:\S|\x{A0})*$` were "no blow-up found"
  in the Rust dialect and are exponential under PCRE2. So was `^(?:\v|\n)*$`.
- For the analysis only, shorthand classes, `\v` and POSIX classes are now the
  union of their readings under Rust, PCRE2 (with and without UCP) and Perl.
  Matching is unchanged. ECMAScript sets are unchanged (they are exact).
- Cost: 68 of 12,965 npm-shaped patterns (82 for a full match) go from clean
  to flagged.
- `redos_pcre2` has non-ASCII leaves and attacks and runs UTF and UTF+UCP.
  Both differentials give up after 20 oracle timeouts in a row, and JIT match
  lines are checked for `(JIT)` too.
