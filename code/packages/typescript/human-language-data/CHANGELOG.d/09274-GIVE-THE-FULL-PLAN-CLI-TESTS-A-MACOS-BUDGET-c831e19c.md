### Give the full-plan CLI tests a macOS budget

- `tests/plan-cli.test.ts`: the three cases that run the complete plan over the
  whole corpus now use `FULL_PLAN_BUDGET`. That is 120 s on Linux and Windows,
  unchanged, and 300 s on macOS. The macOS runner runs this package one file
  at a time (7 GB of RAM). It took 5,034 s there against 929 s on Ubuntu, and
  "does not let an unreadable inventory look like an absent one" passed 120 s
  while every assertion held (#21106). Linux keeps the tight budget, so a
  slower plan still fails there. No assertion changed.
