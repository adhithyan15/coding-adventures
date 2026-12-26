### A deadline for PCRE2 searches in H2

- A PCRE2 search is held to a deadline (`h2::Config::deadline_ns`: 10 s in a
  full run, 2 s in a smoke run). PCRE2's match limit restarts at every start
  position, so it did not bound a search: in the first full run one search of
  an 8,000-character attack took 1,111 s, and H2 took about 16 hours.
- `Pcre2::search_until` searches 256 start positions a call, with PCRE2's
  offset limit, and asks between calls whether the deadline passed. The
  answer is that of one unanchored call. Anchored patterns, and patterns
  holding `\G` or a backtracking verb, keep one call; patterns PCRE2 starts
  at line starts are cut only just after a newline (`src/chunks.rs`).
- `chunks::names_g_or_verb` finds `\G` and verbs as PCRE2 reads them,
  skipping escapes, `\Q...\E` and character classes, so `\(*` (an escaped
  parenthesis, repeated) keeps the deadline. It fails closed: comments,
  flags with `x`, callouts, `\c`, a `\Q` or `\E` at a class start, a POSIX
  name that is not `^` and letters, or an unclosed class or quote keep one call.
  `searched_without_deadline` counts the patterns that an unanchored single
  call still leaves unbounded.
- A long search stopped at the deadline counts as super-linear only if the
  time it ran is already more than 8 times the short search's; otherwise the
  pattern is counted in the new `not_screened_deadline`, never as linear.
  `deadline_ns` is in the results.
- Tests: chunk rules (`smoke.rs`, run by the BUILD), a fake chunked engine
  stopped at the deadline (judged by the lower bound, counted apart, and a
  no-deadline control), and, with the `pcre2` feature, chunked and one-call
  searches answering alike on real patterns and attacks (`tests/pcre2.rs`).
