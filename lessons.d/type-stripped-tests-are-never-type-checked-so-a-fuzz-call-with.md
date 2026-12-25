---
category: Testing & coverage
---

# Type-stripped tests are never type-checked, so a fuzz call with the wrong argument types can pass while mutating nothing

### What went wrong

New tests called `mutateSequence(seedBytes, seed, byte => byte ^ 0x20)`. The
third parameter is a step count, not a byte mutator. `node --test` strips types
without checking them and the package `tsconfig.json` excludes `tests/`, so the
tests passed while mutating nothing. One package whose build type-checks its
tests was the only place it showed.

### What to do

After writing tests in a package whose `tsconfig.json` excludes them, type-check
them once with a temporary config that includes `tests/`. For a fuzz or property
test, also confirm that it reaches the path it claims to (count the refusals).
