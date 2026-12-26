## [Unreleased] - Build and publish in separate jobs

- The deploy workflow builds in a job with read access only, installing with
  `npm ci`, and publishes from a second job that runs nothing from the
  repository.
- The actions in the build job are pinned to commit SHAs.

