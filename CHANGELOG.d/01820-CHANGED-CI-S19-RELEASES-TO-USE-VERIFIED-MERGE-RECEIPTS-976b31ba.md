### Changed CI-S19 releases to use verified merge receipts

- Replaced the timed CI-S19 release interval with one ordinary release or
  reviewed update per verified PR merge into `main`, identified by its PR
  number and merge commit SHA. Capacity-gated allowances remain available
  until spent once under an owner-authored receipt.
