---
category: CI & GitHub Actions
---

# CI backpressure is a reason to stop pushing, not a reason to stop producing work

On 2026-12-26 CI, on the free plan, accepted no jobs for about 4.5 hours. The
coordinator spent that time maintaining branches that were already finished and
started no new work, until the owner pointed out that work can be finished and
stored locally while CI is unavailable.

The mistake was treating "I must not push" as "I have nothing to do". CI capacity
is scarce; local disk and compute are not.

Under contention, keep producing crates (branch, PR body, review record, check
record), back each one up to origin without opening a PR once its security
review has passed, and open the PRs oldest base first when the queue allows. The
rule is
`code/specs/CI-warehouse-pattern.md`.
