---
category: Repo policy / workflow reminders
---

# State a measured result in a commit message only after the run that produced it has finished

**What went wrong.** A BVM21 commit described three boards' pilot runs as
"all 810 matching the oracle" while the third board's 270 trials were
still running. The two finished boards accounted for 540; the third number
was a prediction written as a result. It was caught before the push, by
rereading the message against the run logs, and the message was amended
to say what was true at commit time.

**Why it matters.** A commit message is evidence: the paper and its
evidence bundles point at commits, and a reader cannot tell a predicted
count from a measured one. A result that later turned out different (a
hung cell, a mismatched trial) would sit in history contradicting the
data.

**What to do.** Before committing, check every number in the message
against an artifact that exists now (a sweep log, a comparison report).
For a run still in progress, say so ("the third board's run was still
running at this commit") and report its result later, in the report or a
follow-up commit, never in advance.
