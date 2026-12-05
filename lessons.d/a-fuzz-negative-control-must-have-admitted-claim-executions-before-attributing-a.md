---
category: Rust
---

# A fuzz negative control must have admitted claim executions before attributing a caught fault

A fuzz negative-control candidate can return a registered failure such as
`corpus-mismatch` when its input refinement admits no values. Counting that
failure as “caught” claims the candidate evaluated the operation even though it
never began claim evaluation. Keep the private campaign `Stats.admitted` value
with the fuzz result and exclude zero-admission results from `caught_by`.
Continue to later candidates, and keep a regression with both a zero-admission
candidate and a genuinely admitted failing candidate. This is only a lower
bound: admitted failures still need typed source-origin classification before
they can establish fault detection.
