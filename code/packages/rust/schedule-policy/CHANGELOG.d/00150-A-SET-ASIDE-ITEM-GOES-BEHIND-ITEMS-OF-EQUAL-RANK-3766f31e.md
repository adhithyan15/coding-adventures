### A set-aside item goes behind items of equal rank

#### Fixed

- A set-aside item ranked `i64::MAX` could be served before real items of that
  rank (`EarliestDeadline` without a deadline). Its tie key now follows every
  id.
- README sizing advice: `max_scan` must be more than the refusals `accept` can
  make; the `max_scan = 0` bound is stated correctly.
