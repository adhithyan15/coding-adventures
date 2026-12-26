## 2026-12-26: sweep summary and oversize members

- The sweep summary has `rejected=N`, the checks that passed because a damaged
  or over-limit input was refused or flagged. A rise is now visible.
- An oversized archive member named `.jpe` or `.jfif` fails the run like a
  `.jpg` one. The check still goes by file name, which IC19 now says.
