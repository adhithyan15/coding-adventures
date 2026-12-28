### The ambiguity check is compared with z3

- `tests/z3_crosscheck.rs` (ignored; needs `z3`) writes "some text has two
  results" as booleans over spans for 2,000 small capture-free patterns and
  texts of up to 5 letters. Verdicts and shortest-witness lengths agree.
