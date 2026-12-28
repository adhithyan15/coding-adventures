---
category: Repo policy / workflow reminders
---

# A commit's Co-Authored-By trailer names the model that actually wrote it

Between 2026-12-26 and 2026-12-28 a coordinating session (Opus 5.5) told its
subagents, in their briefs, to end every commit with
`Co-Authored-By: Claude Opus 5.5`. It also bulk-rewrote 13 queued branches,
changing accurate `Claude Sonnet 5.6` trailers to Opus 5.5. Its reasoning was
that the repository squashes with `COMMIT_MESSAGES`, so every trailer lands on
main.

The squash is why accuracy mattered, not a reason to unify. Sonnet and Fable agents
had written most of those commits, so the permanent history would have credited
the wrong model. A reviewer flagged it, and on 2026-12-28 the owner ruled: name
the real model.

The repair was expensive:

- 21 pushed branches were rebuilt under new `-rN` names, with identical trees
  and only the `Co-Authored-By` lines changed.
- Every commit had to be matched to its writer from the session transcripts.
  The first rule tried, "the first transcript to print the SHA", got 7 commits
  wrong: a coordinator that runs `commit-tree` without printing the SHA defeats
  it, and so does any rebase or re-sign. The rule that works is the first
  `git commit`, `commit-tree` or `merge` tool call that carries the commit's
  subject.
- Every rebuilt branch then needed an independent review and re-queueing.

### The rule

- Each agent signs its own commits with its own model (`Claude Sonnet 5.6`,
  `Claude Fable 5.2`, `Claude Haiku 5.5` and so on).
- A coordinator's brief never dictates another model's name.
- Merges and re-ranks name the agent that made them.
- Cherry-picks and rebases keep the original writer's trailer.
- Every commit keeps its `Claude-Session` line.
- Trailers are never rewritten to one uniform model.

### How to apply it

In a brief, ask for the writer's own identity rather than spelling out a name:

```text
End each commit with
Co-Authored-By: Claude <your own model and version> <noreply@anthropic.com>
followed by the Claude-Session line.
```

Before pushing, spot-check the trailers against who wrote each commit.
