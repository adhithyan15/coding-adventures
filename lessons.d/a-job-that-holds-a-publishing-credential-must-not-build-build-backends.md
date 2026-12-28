---
category: Supply chain & CI pinning
---

# A job that holds a publishing credential must not build: build backends and gemspecs are arbitrary code

**What went wrong.** `publish.yml` ran `python -m build` in the job that held
`id-token: write`, and `maturin sdist` in another. Any build dependency could
have minted a PyPI token. `gem build` ran in the job with the RubyGems key,
where a gemspec could have changed `PATH` or `$GITHUB_ENV` for the push step.
Keeping a secret in one step's `env:` does not isolate it from earlier steps of
the same job.

**The fix.** Build in a `contents: read` job, record a sha256 manifest, and
publish from a job that only verifies and uploads.
`code/scripts/tests/test_publish_workflow_jobs.py` fails if a job holding a
credential gains a build step or a third-party action.

**What to do differently.** Before adding a step to a publishing job, ask
whether it runs code from a dependency. Note also that the dependency policy's
"may only shrink" rule rules out adding an uploader such as `twine`; a
registry's upload API is often small enough to call from a repository script.
