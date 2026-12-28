- Security: the generated Pages workflow publishes only from `main` and refuses
  a re-run once `main` has moved past the run's commit. Its build job is limited
  to 30 minutes. Every `uses:` in the generated Pages and Electron release
  workflows is pinned to a full commit SHA, with the version in a comment.
  Workflows generated earlier are not rewritten.
