## [Unreleased] - Time limits, and no publish on a re-run

- A generated deploy workflow has time limits, queues behind the other
  `gh-pages` writers and publishes only on a first attempt; its README says to
  recover with a new run from `main`. The publishing job's first step
  refuses a re-run, so "Re-run failed jobs" fails too.
- A re-run now fails with a message saying to start a new run from `main`,
  instead of finishing green without publishing.

