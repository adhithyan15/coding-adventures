## Unreleased: the budget is where the run may stop

- Fixed: `run_blink` rejected its own runs since the runtime began comparing
  budgets only at check points. It now expects the first check point at or
  past the budget (8 for budgets 1 to 8, 101 for 100, 1,003 for 1,000), one
  held handle and one close on every run.
- The internal event bound is 1,011.
