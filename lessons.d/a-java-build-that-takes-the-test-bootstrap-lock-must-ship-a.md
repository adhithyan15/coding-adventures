---
category: CI & GitHub Actions
---

# A Java BUILD that takes the test-bootstrap lock must ship a BUILD_windows

JUnit wave 8 (#21663) moved `java/wave` onto test-bootstrap. Its new `BUILD`
starts with the shared lock prologue (`L=../../../../.build-locks/...; mkdir ...`).
The package had no `BUILD_windows`, so the migration agent added one. A reviewer
deleted it as scope creep, and the `detect` job failed with "sets L in a way
`cmd /C` cannot run on Windows (cmd reads L as the command name)". Without a
`BUILD_windows`, the build tool runs `BUILD` through `cmd /C` on Windows.

Fix: restore the avl-tree `BUILD_windows` (deps line plus the plain `gradle ...`
command, no lock).

Do differently: whenever a `BUILD` gains shell syntax (variable assignment,
`while`, `trap`), check that a `BUILD_windows` exists. A file a migration
creates is not scope creep just because the package lacked it before. Before
pushing, the build tool's BUILD/CI validation catches this locally: build
`code/programs/go/build-tool` and run it on the diff, or compare against a
migrated package's file list.
