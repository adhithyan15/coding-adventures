## [Unreleased] - Time limits, and no publish on a re-run

- The deploy jobs have time limits, and only a first attempt publishes: the
  publishing job's first step refuses a re-run, "Re-run failed jobs" too. To
  recover from a failed deploy, run the workflow from `main`; a re-run does
  not publish.
- A re-run now fails with a message saying to start a new run from `main`,
  instead of finishing green without publishing.

