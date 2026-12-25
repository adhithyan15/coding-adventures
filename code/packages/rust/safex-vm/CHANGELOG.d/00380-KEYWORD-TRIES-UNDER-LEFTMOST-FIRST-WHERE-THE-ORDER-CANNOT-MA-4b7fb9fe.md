### Keyword tries under leftmost-first, where the order cannot matter

- Under `leftmost-first`, a choice whose branches are all literals, none a
  prefix of another, is now lowered as a keyword trie. Before, no choice was
  shared under `leftmost-first`, which the regex front end always uses, so
  `Sherlock|Holmes|Watson|Irene|Adler` cost two steps a keyword at every
  position (9 steps a character, now 4).
- `trie::order_free` decides it: with no prefix, at most one word matches
  where a thread enters the choice, so the order of the branches cannot
  change a result. Choices with a prefix (`ab|a`) or another branch
  (`foo|[0-9]+|bar`) stay unshared, as written.
- Tests compare the shared and unshared programs under `leftmost-first` on
  45,000 inputs, spans and captures included, and the shared program with the
  exhaustive oracle. A test-only `Sharing::IgnoreOrder`, which shares every
  list, is the negative control: the comparison catches it in 231 of 2,000
  cases.
- SAFEX21 §5.2 replaces "keyword tries are not used under `leftmost-first`"
  with this rule and its argument.
