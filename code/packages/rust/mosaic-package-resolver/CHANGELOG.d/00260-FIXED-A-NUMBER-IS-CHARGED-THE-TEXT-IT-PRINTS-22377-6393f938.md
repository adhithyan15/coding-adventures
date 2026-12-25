### Fixed — a number is charged the text it prints (#22377)

`max_bytes` counted every number as 8 bytes, the size of an `f64`.
Emitters write a number with `Display`, which prints it in full decimal:
a 309-digit literal, which the lexer accepts, is written as 309
characters, and the smallest subnormal as 326. So what emitters wrote
could pass `max_bytes` by about 40× (LOW, CWE-770).

- `value_bytes` charges a number `printed_len(n)`: the bytes `Display`
  writes, counted by a `fmt::Write` that only counts, so no text is
  built. That is at most 327.
- Folding runs after the charge and never adds to it. A constant
  expression folds to a keyword, a string without its quotes, or a
  number that prints at most one digit longer than its literal
  (`99999999999999999` prints as `100000000000000000`). The expression's
  brackets alone more than pay for that. Number tokens are digits and
  `.`, never an exponent.

Tests (`tests/bytes.rs`):
- the oracle counts a number's printed length;
- `a_number_is_charged_the_text_it_prints`: 309-digit, 326-character and
  one-digit numbers, each at its exact byte boundary;
- `a_long_number_fanned_out_is_refused`: 1,000 readers of `1e308`,
  refused under a budget the old count fit with room to spare;
- `a_folded_value_is_within_its_charge`: folds to a number, a keyword
  and a string, each under the charge of its expression;
- a unit test pins `printed_len` to `Display` on the edges of `f64`
  (327 at most, 309 for `f64::MAX`).

Three of them fail on the old code. Mutants (capped at 8, off by one,
counting only the last piece written): 3, all killed.
