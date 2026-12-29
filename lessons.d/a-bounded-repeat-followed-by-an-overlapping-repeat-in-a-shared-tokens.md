---
category: Cryptography & security review
---

# A bounded repeat followed by an overlapping repeat in a shared .tokens regex backtracks exponentially in Ruby and Python even though Rust is unaffected

A CSS hex escape was written as `hex{1,6}` followed, through the enclosing
repeat, by name characters that include the hex digits. Every split matched, so
a failing `FUNCTION` match took exponential time (CWE-1333): 16 s for ten
escapes in Ruby. Rust's engine hid it, and every Rust test passed.

The fix lets the escape take more digits only when whitespace ends them.

For any change to a `.tokens` pattern: check that two adjacent repeats cannot
consume the same text; time a long matching run followed by a character that
cannot match, in a backtracking engine; and check `Regexp.linear_time?` in Ruby,
which also rejects bounded repeats such as `{0,5}`, so spell them out. A
replacement pattern needs an equivalence check in every token that uses it:
the first proposed fix silently changed `DIMENSION`, whose unit holds no bare
digits.
