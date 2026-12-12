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
