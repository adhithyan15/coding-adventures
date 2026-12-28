---
category: Repo policy / workflow reminders
---

# Bound diagnostic output before formatting per-record graph details

A private graph reconciliation report was read with a per-record dump that
included every unreachable expression. The tool truncated a very large output,
hiding useful later context. Its display token cap limited what was shown, not
what the program formatted and emitted.

Print aggregate dispositions first and explicitly cap record/node samples
before building their printable objects. Keep complete detailed evidence in
the bounded private report. Inspect only the fields needed for the next
decision; a tool-side truncation budget is not a substitute for bounded
diagnostic output, even when the underlying computation is bounded.
