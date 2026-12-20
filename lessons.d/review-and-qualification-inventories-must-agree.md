---
category: Testing & coverage
---

# Review and qualification inventories must agree

What went wrong: a security review found a normative API-test count that did
not match the selected test inventory, and the CI gate omitted the new receipt
contract path. The runner's temporary directories also relied on the process
umask while the contract promised private output, and one cleanup error path
could skip worktree removal.

The fix updates the normative counts and path selector, creates private
directories with restrictive permissions at creation time, and attempts
non-forcing worktree cleanup even when source restoration fails. Review the
contract, exact test names/counts, qualification input list, CI path selectors,
and implementation together whenever one of those inventories changes. Keep
failure-path tests for both cleanup and restoration errors.
