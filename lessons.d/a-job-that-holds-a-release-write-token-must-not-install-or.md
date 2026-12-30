---
category: Supply chain & CI pinning
---

# A job that holds a release write token must not install or build anything

**What went wrong.** The extension release workflows ran `npm install`, with
lifecycle scripts, and the build in the same `contents: write` job that
published. `persist-credentials: false` did not help: a malicious dependency
could still wait for the token, alter the zips or rewrite the publish script
before it ran.

**The fix (release workflows).** Build in a `contents: read` job and upload the
files. Publish in a `contents: write` job that checks out only `code/scripts`
and downloads the artifacts into their own directory.
`release_write_jobs.py` allowlists what such a job may use and run. A list of
forbidden commands was tried first; `if npm ci`, `timeout 60 npm ci` and
`bash -c` all walked past it.

**What is still open.** A compromised dependency can still change the files its
job builds. A digest passed as a job output lets the publish job detect a later
job replacing a data artifact; it does not help if the job that computed it was
compromised, and it is not applied to binary payloads. `deploy-*.yml` is handled
separately: another branch splits 17 of them, and `deploy-blog`,
`deploy-products` and `deploy-root` remain.

**What to do differently.** Treat the write token as belonging to every program
in its job, and list what may run there rather than what may not.
