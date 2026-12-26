## [Unreleased] - Build and publish in separate jobs

- The deploy workflow builds in a job with read access only (`npm ci
  --ignore-scripts`, actions pinned to commits, `check-dist`) and publishes from
  a second job that runs nothing from the repository.

