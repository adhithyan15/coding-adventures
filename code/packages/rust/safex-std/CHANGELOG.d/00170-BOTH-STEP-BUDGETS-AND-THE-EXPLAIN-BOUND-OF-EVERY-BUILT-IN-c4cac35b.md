## Both step budgets, and the explain bound of every built-in

- SAFEX22 §6 and the README gave only the 200,000,000 iteration budget of
  `find_all`, `split` and `replace`. `find` and `is_match` stop at
  `max_match_steps`, 100,000,000: a `host_name` search completes up to about
  78,000 bytes with them, not 157,000.
- `date_time` in a search also passes that budget inside 1 MiB, at about
  800,000 bytes of a long fraction. `http_url` comes close without passing.
- §6 has a column with the `explain` bound P of every built-in, and says to
  size budgets from it. `tests/costs.rs` pins every P and both cut-offs.
- §9 now describes the search for worst shapes as `tests/costs.rs` does.
- The test no longer pins the `find_all` cut-off to exact byte counts.
