---
category: CI & GitHub Actions
---

# When one workflow gets a fix for a shared CI hazard, apply it to every sibling workflow with the same step

The three Forme site workflows (deploy-blog, deploy-products, deploy-root) each
run a "Prove write-free target plan" step: `forme deploy --dry-run`, which reads
GitHub Pages metadata through the REST API. Unauthenticated, those reads share
the runner IP's 60-requests-an-hour limit. deploy-blog and deploy-products were
given `GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}` (read-only, `contents: read`)
with a comment saying why; deploy-root's build job was not. On 2026-12-09 that
step failed twice with `E_DEPLOY: FORBIDDEN: GitHub API returned 403: API rate
limit exceeded`, on PRs (#21081, #21087) that did not touch the landing page.

Fix: the same env block on deploy-root's dry-run step.

Do this: when a fix lands for a hazard in a step that several workflows share,
grep every workflow for that step (`git grep -n "deploy:dry-run" .github/workflows`)
and fix them all in the same change. A flaky gate on unrelated PRs teaches
people to ignore red.
