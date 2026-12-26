## [Unreleased] - One command per line in the deploy

- The deploy workflow installs each package in its own subshell, with the
  same `--omit=dev` flags as before, and the fixture catalog check runs in the
  validation job that the build waits for.

