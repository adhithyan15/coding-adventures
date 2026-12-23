### explain says what its verdict covers

- The report says the backtracking verdict is of one search, not of repeating
  it (`find_all`, `matchAll`), and that Rust's own `regex` is linear.
- `Explanation` carries `dialect` and `api`.
- README and SAFEX21 §7.5 say that the model ignores branch order when looking
  for a success, so it is conservative, and that "under the cap" can still be
  tens of thousands of steps a character.
