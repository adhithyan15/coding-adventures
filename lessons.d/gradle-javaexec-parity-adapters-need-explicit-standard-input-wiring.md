---
category: Testing & coverage
---

# Gradle JavaExec parity adapters need explicit standard input wiring

A JSON-lines parity adapter launched as a Gradle `JavaExec` task sees EOF by
default even when the Gradle command itself receives input on stdin. Set the
task's `standardInput = System.in` explicitly. Otherwise a runner can report
zero adapter outputs without exercising the Java parser at all.
