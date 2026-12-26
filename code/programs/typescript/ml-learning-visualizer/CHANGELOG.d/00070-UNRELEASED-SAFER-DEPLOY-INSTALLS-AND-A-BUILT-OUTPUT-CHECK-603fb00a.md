## [Unreleased] - Safer deploy installs and a built-output check

- The deploy workflow installs with `--ignore-scripts` and runs `check-dist` on
  the built files before publishing them.

