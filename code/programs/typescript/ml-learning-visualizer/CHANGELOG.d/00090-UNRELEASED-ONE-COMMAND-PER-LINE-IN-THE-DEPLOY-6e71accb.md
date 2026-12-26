## [Unreleased] - One command per line in the deploy

- The deploy workflow installs each package in its own subshell, now with
  development dependencies too (no `--omit=dev`), and the fixture catalog
  check runs in the validation job that the build waits for.

