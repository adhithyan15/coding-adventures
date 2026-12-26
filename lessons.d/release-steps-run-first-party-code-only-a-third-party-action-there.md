---
category: Supply chain & CI pinning
---

# Release steps run first-party code only: a third-party action there is a supply-chain path into what users download

**What went wrong.** Six workflows published releases through
`softprops/action-gh-release`. It was pinned to a SHA, but it still ran someone
else's code next to a `contents: write` token and the files users download, and
every dependency bump re-reviewed that code only as a new SHA.

**The fix.** `code/scripts/publish_github_release.py` does the same with the
preinstalled `gh`. `code/scripts/check_release_workflow_actions.py` refuses any
third-party action in a publishing workflow unless
`code/scripts/config/release-third-party-actions.json` lists it for that
workflow with a justification.

**What to do differently.** In a release or publish path, reach for `gh` or a
repository script first. If an action is truly needed, add an allowlist entry
in the same pull request so the reviewer sees the new trust. Pass tags, bodies
and other values into `run:` steps through `env:`, never as `${{ }}` text.
