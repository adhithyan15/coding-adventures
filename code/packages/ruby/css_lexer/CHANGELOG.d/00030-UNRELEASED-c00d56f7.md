## Unreleased

### Fixed
- CSS escapes, non-ASCII identifier characters and form feed now lex
  (`_grammar.rb` regenerated from `css.tokens`, #23118).

- Security (CWE-1333): escapes in identifiers no longer backtrack
  exponentially; every pattern containing one is `Regexp.linear_time?`.
