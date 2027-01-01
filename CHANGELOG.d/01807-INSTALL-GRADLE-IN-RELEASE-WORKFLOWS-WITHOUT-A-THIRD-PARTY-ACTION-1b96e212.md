### Install Gradle in release workflows without a third-party action

- `release-engram.yml`, `release-journal.yml` and `release-task-app.yml` run
  `code/scripts/ci/install_gradle.py` instead of `gradle/actions/setup-gradle`.
  It downloads Gradle 9.9.4, refuses it unless its SHA-256 matches the committed
  one, and puts it first on `PATH`. The action was given no version, so these
  builds used to run the runner image's unchecked Gradle.
- Release jobs no longer restore a Gradle cache.
- `gradle/actions/setup-gradle` left the release third-party action allowlist.
  `ci.yml` still uses it, where its cache matters.
