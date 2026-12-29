## Unreleased — `let*` highlights whole (#24170)

- The keyword pattern lists longer keywords first, and a keyword ending in
  punctuation is terminated by a delimiter lookahead instead of `\b`, so
  `let*` is no longer missed or highlighted as `let`.
