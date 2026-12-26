---
category: CI & GitHub Actions
---

# Under CI contention, warehouse PR-ready branches locally and push FIFO when the gate opens; never let CI block local work

**Symptom.** The repository runs on GitHub Actions' free plan, so long queues
are normal. Work that waited for CI stalled, and pushing into a full queue only
made it longer.

**Fix.** Follow [CI-S21, the warehouse pattern](../code/specs/CI-S21-warehouse-pattern.md).
Commit finished work until it is PR-ready (tests, BUILD, security review
recorded against an exact SHA), then push the branch without a PR and stack
dependent work on it. A branch push starts no CI (`ci_push_triggers.py` keeps
it so); run that check in the branch's worktree before every push, and push
one branch per `git push`. Unreviewed WIP stays local. Only
opening a PR, or pushing to a branch that has one, waits for the gate. Open PRs
oldest base first:

```bash
python3 code/scripts/ci_queue_gate.py
```

**Next time.** A closed gate or backpressure means keep working locally, keep
pushing reviewed branches, and check again in about an hour. Never cancel
others' runs, push empty commits or weaken a gate to get through.
