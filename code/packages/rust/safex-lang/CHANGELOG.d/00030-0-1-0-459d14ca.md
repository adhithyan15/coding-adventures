## 0.1.0

Fixes from the second security review of the front end.

- `explain` said "issues: none found" about patterns it had not fully analysed:
  deferred for a parameter, over budget, or in a refused file. It now lists
  what was `NOT ANALYSED`. A pattern waits only for the parameters it uses.
- The language rules copied the set of present captures at every optional part
  and branch, which is quadratic. They now undo what each one added.
- One pattern with many comparisons could use up the `explain` budget of the
  others. It is charged for at most the eight that are checked.
- The memory tests did not notice when a lowering charge was removed. The bound
  is 32 MiB, one test function measures, and each charge has a shape whose
  diagnostic names it.
