---
category: Testing & coverage
---

# Global mutation anchors must include the owning operation context

The Ubuntu CI job `152486838549` for PR `21594` exposed a source-control
collision in the RESET negative-control harness. The nonempty-payload guard
was counted globally, but the same generic shape also appeared in the PONG
path, so the source test expected one occurrence while the real source had two.

Anchor a mutation to the complete owning operation context: for RESET, include
the `RESET_VM` checked exchange immediately before the payload guard. Fail
closed when that contextual anchor is missing or duplicated. Keep shared
helpers globally anchored when their intended implementation is outside the
operation method; do not force every mutant through one method locator.

In a Linux diagnostic using ten selected workspace packages, all 19 Python
tests and all 24 Rust client tests passed in the applicable suites. Both
compiled mutants failed at their expected assertions.
