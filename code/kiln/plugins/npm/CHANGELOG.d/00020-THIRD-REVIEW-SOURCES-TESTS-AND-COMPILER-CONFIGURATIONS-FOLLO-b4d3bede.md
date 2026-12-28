- Third review: sources, tests and compiler configurations follow one text rule
  (`source-text-encoding`), since line separators, lone carriage returns and
  UTF-16 made the tools read different files. A package imports itself only by
  its exact name, its manifest has no `exports` or `imports`, and escaped
  letters in sources are refused.
