---
category: Testing & coverage
---

# Canonicalize ordinary executable fixtures before a no-follow production check

An ordinary PATH lookup can return a symlink, while a strict executable
inspector correctly rejects that spelling with `O_NOFOLLOW`. A fixture that
passes `/bin/true` or an unresolved PATH candidate can therefore pass on one
Linux image and fail before reaching its intended fault assertion on another.
The failing CI log does not, by itself, identify the hosted link target.

Resolve ordinary fixture tools only from the launcher's explicit path list,
reject empty or relative entries, and verify the resolved leaf is a regular
executable. Keep production no-follow checks unchanged. Test the boundary with
an owned copy of an independently pinned executable: resolution of its alias
must return the exact regular target, direct production inspection of that
alias must still refuse it, and the target's bytes, size and digest must agree.
Do not prepare this oracle by calling the resolver it is intended to test.
