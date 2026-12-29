## Added bounded Rosie R0a syntax

- Recognize a solitary quoted literal or explicit raw groups through canonical
  shared grammars and generated native tables; preserve nested structure and
  exact source byte intervals. No matching, VM IR or upstream runner.
- Admit only nonempty printable ASCII and escaped quote/backslash; refuse
  cooked/ambient sequences, comments and other semantics without judging
  upstream validity. Pin source evidence and independent fixture expectations.
- Bound source, all lexer pieces, descriptors, coordinate work, nesting before
  parser recursion, decoded bytes and typed conversion. Include owned faults
  for range/ordinal/kind refusal, storage, semantics, spans and dropped input.
