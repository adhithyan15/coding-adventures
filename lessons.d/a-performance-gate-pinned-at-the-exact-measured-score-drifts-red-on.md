---
category: CI & GitHub Actions
---

# A performance gate pinned at the exact measured score drifts red on generated pages

**What went wrong.** PF-013 raised the `/factory/` Lighthouse performance gate
from 0.95 to 0.97 when the page measured exactly 0.97 on five of five samples.
The page is generated from repository activity (the "Now building" feed and the
"Recently learned" lessons). `perGroup` capped changes per product line but not
the number of lines, and lesson rows were unclipped, so the page grew from
53 KB to 64.8 KB as main moved. It then scored 0.96 on three of five samples
and failed the products deploy check on PRs that never touched `code/sites/`.

**Why it slipped.** Two independent things were set at the edge: the score
threshold equalled the measured score (no headroom for runner noise), and the
page size was bounded only per group, so it still grew with repository
activity.

**What to do.**
- When a page's content is generated from the repository, bound its bytes
  deterministically: cap counts at every level (groups *and* rows) and clip
  free text, and prove the bound with a test that renders hostile input.
- Gate on the bound as well as the score: a byte ceiling just above the proved
  bound fails on growth before the Lighthouse score drifts.
- Do not set a score threshold at the exact measured value; leave measurable
  headroom, or the gate turns red from noise and growth rather than from a
  regression in the PR under test.
- `/factory/lessons/` is uncapped and also sits at exactly 0.97; it needs the
  same treatment (pagination or a proved bound).
