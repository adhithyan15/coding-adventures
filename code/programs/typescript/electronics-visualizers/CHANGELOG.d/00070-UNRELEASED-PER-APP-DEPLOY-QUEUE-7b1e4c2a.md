## [Unreleased] - Its own deploy queue

- Deploys no longer wait behind other apps' builds: the workflow queues as
  `deploy-electronics-visualizers`, and only the publishing job takes turns, in the
  `gh-pages-deployment` queue.
