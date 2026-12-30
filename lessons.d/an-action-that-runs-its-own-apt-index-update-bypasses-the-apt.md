---
category: CI & GitHub Actions
---

# An action that runs its own apt index update bypasses the apt wrapper, so prune vendor sources before it

On 2026-12-16 the `Forme release (linux)` job failed on PR #21548, a site-only
change. `browser-actions/setup-chrome` with `install-dependencies: true` runs
its own apt index update, and the runner image's preinstalled
`packages.microsoft.com` source answered 403, so apt exited 100.

The repository already routes every workflow apt call through
`code/scripts/ci/apt-install.sh`, which prunes vendor sources to an Ubuntu
allowlist first, and `test_apt_install.py` scans workflows for direct apt
update calls. Neither could see this one: the command lives inside a
third-party action, not in the workflow text.

Fix: before each `setup-chrome` step that installs dependencies, run
`APT_PRUNE_ONLY=1 bash code/scripts/ci/apt-install.sh`. That reuses the wrapper's
allowlist and its "the Ubuntu archive survived" assertion, and stops before
apt. The new test `test_every_setup_chrome_that_installs_dependencies_prunes_first`
pins this, and it found two deploy workflows with the same exposure.

Do differently: when a contract test scans workflow text for a command, also
ask which pinned actions run that command internally, and guard them by step
shape (`uses:` plus inputs) instead of by command text.

Later: `setup-chrome` was replaced by the local `.github/actions/setup-chrome`,
which installs its libraries through `apt-install.sh`. The prune-first test was
replaced by `test_setup_chrome_installs_its_libraries_through_the_wrapper`.
