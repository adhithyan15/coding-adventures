### Store the todo-and-skip specimen as data

- `tests/fixtures/never-pass/todo-skip.ts` is now `todo-skip.ts.txt`, written out as `.ts` in a temporary directory by the self-test. CI-S15 rejected its deliberate `it.skip` as a committed disabled test.
- The self-test now also checks the exact skip and todo lines the runner reports, with a negative control that re-enables `it.skip`.
