---
category: CI & GitHub Actions
---

# On the free Actions plan, warehouse finished PRs instead of pushing them into a long CI queue

Several agents pushed PRs and follow-up commits as soon as each was ready. The
free plan runs only a few jobs at once, so the queue sat at 50 to 120 runs, and
every extra push made it longer. On a PR branch `ci.yml` cancels the superseded
run, so a second push also threw away the first run's partial work.

Finish the item completely on your machine (tests, security review, PR body
stored as a git note and in the root commit message), park the branch on
`origin` without a PR, and open the PR only when the gate in
`code/specs/CI-S19-ci-warehouse.md` is open. Meanwhile branch on top of it and
keep working. Pushing a branch with no PR starts no workflow.

### Do differently

- A draft PR is not parking: `pull_request` workflows run on drafts.
- A push uses the workflow files of the pushed commit, so auditing main alone
  does not prove a parked branch is free.
- After a parent is squash-merged, a child can conflict with its own base on a
  plain merge of main. Follow section 7.1 of the spec; do not rebase.
