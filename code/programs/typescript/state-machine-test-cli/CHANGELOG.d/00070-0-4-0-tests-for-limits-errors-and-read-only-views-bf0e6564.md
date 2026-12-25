## 0.4.0 - tests for limits, errors and read-only views

- New tests for issue #22603: error codes and no echoed input, name limits and
  byte order, read-only getters, the PDA stack limit and trace memory, subset
  construction budgets, hostile names in DOT and ASCII output.
- The PDA move-limit test reaches 65,537 moves with an extra hop, because a
  stack 65,537 deep is now refused first. Two NUL tests no longer use `""` as a
  state name, which is now refused.
- Added tests for the state and symbol limits, the `minimize` work budget, the
  bounded and escaped `validate` warnings, linear trace printing and editing a
  read-only copy.
