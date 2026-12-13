---
category: Testing & coverage
---

# Tool timeouts can leave builds holding shared locks

Several validation commands exceeded the tool's output window but continued
running. Later checks accumulated behind the same Cargo target lock, including
a reviewer's independent check, and indiscriminate cleanup interrupted that
review too.

Run long validations in an explicitly tracked terminal session and poll that
session to completion. Before stopping a lingering compiler, inspect its
working directory and ownership rather than matching only the command name;
shared worktrees can have intentionally concurrent reviewers.

VER35bb spec preparation started a commit before collecting a yielded fetch/
merge/status session. Even an already-up-to-date line is not process completion.
Poll every returned session ID to its final exit before dependent shared Git
mutations; do not infer completion from partial output or a fast command.

VER35 runtime merge repair advanced after a poll itself yielded a still-running
session. Awaiting the poll call is insufficient: inspect its returned session ID.
In the tool orchestrator, print the result and exit the cell when a session ID
remains; only a later completed poll may unlock dependent Git mutations.
Re-read origin/main and both merge parents after any accidental overlap.

An approved warehouse push also returned an uncollected session before a later
fetch/merge began. Collect the push first, even when an intervening API call
seems long enough. Afterward verify the exact reviewed remote head and both
merge parents; elapsed time is not completion evidence.
