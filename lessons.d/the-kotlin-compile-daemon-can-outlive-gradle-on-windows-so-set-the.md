---
category: Cross-platform & Windows BUILD_windows
---

# The Kotlin compile daemon can outlive gradle on Windows, so set the compiler to in-process

On PR #21712 (JUnit -> test-bootstrap native wave) the Windows shard failed
kotlin/sha256-native even though every TAP case passed and Gradle printed
`BUILD SUCCESSFUL`. The build tool reported:

    command 1 of 1 `cargo build ... && gradle ... test check` exited but left a
    background process still holding its output open

The Kotlin Gradle Plugin starts a Kotlin compile daemon that inherits the
build's stdout/stderr handles. On Windows it can outlive `gradle --no-daemon`,
so the build tool's WaitDelay expires and the package fails. It is
intermittent: kotlin/md5-native, configured identically, passed in the same
job.

Fix: give the package a `gradle.properties` with

    kotlin.compiler.execution.strategy=in-process
    kotlin.incremental=false

This was already done for kotlin/microbenchmark, kotlin/rank-statistics and
kotlin/test-bootstrap (see their CHANGELOGs), but never recorded as a lesson,
so new and migrated Kotlin packages kept missing it.

Rule: every Kotlin package that runs on the Windows shard should carry that
`gradle.properties`. When a Windows Kotlin build fails with "left a
background process" after a successful Gradle run, this is the first thing to
check.
