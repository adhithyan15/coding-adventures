# F12 phase 2: the incremental path's scan cache

Part of the Go F12 phase 2 port (spec F12 §3 and §7, issue #21952), ported
from the Rust port's hardening (#21934): re-lexing must never repeat a pattern
scan, because the parser's token source charges a token only for the
characters it consumed, not for what the regular expression read.

## Added

- The scan cache (`grammar_lexer_f12_scan.go`). On the incremental path
  (`NextTokenInMode`), which rule matches at a position, and how long, is
  remembered by **(byte position, dispatch table tried)**; skip-pattern scans
  by position. Keyword and reserved-word resolution, quote stripping, flags,
  bracket depths and transitions still run for every token, so a cached scan
  gives exactly the token a fresh one would, errors included. The cache is
  a pure function of the source, so it survives `Restore`; memory is one
  small entry per position and table lexed.
- `GrammarLexer.ScanCount() int`: the scans the incremental API actually ran.
  Deterministic, so tests assert "never rescans" by counting, not by timing.

## Why the key is the table

The Rust port keys by group name and needs reserved ids for names the
grammar does not define (they scan the default patterns, and once bypassed
the cache). In Go every name resolves to a `*ruleTable` built once by
`Compile`, an undefined name to the default table, so the table pointer *is*
the pattern list tried and no name can bypass the cache.

## Unchanged

- `Tokenize` and the compiled fast paths never build or consult the cache:
  `matchToken` and `trySkip` take one nil check, then either ask the cache or
  run their unchanged first-match loop; the code after the match is shared
  by both paths. Interleaved A/B runs of the `Tokenize` benchmarks (strace,
  JSON, es2025) are within noise of the base. (A first draft that moved the
  post-match code into its own function cost about 20% on strace, from
  returning the token through one more call.)
- Not in scope: charging a failed scan for the bytes it examined (F13, issue
  #21944).

## Verification

- `f12_scan_cache_test.go`: 50 rounds of rewinding to every token boundary
  over a 5 KB failed-quote scan run no new scan; one scan per position and
  mode; an undeclared pushed mode shares the default's entries; `Tokenize`
  builds no cache; empty-match errors replay from the cache.
- Negative controls: not storing token scans, not storing skip scans, and
  keying by position alone each fail the suite (the last also fails three
  existing F12 tests); restored by checksum.
- The F12 all-grammar equivalence suite passes with the cache in place.
