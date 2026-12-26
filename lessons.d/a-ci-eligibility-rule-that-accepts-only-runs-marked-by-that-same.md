---
category: CI & GitHub Actions
---

# A CI eligibility rule that accepts only runs marked by that same rule needs an independent way to start the chain

Issue #22504 asked that a main run which fell back to `github.event.before` never become the next diff base. Accepting only push runs that used a proven base looks right, but no run could ever qualify: none carried the record at rollout, and one fallback for exceeding the range cap leaves the last proven run further behind every time. The fix lets a green forced full build, which needs no base, start the chain. Before adding an inductive rule ("good if built on good"), name its base case and check against live run history that the base case occurs; here the last green scheduled full build was four weeks old.
