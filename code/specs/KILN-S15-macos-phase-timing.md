# KILN S15 — Mac acceptance phase timing

Status: specification only. This work measures existing required checks; it does not change their results or the under-600-second target.

## Purpose

S15 adds labeled wall, user-CPU, and system-CPU timings for selected foreground commands in the existing macOS Mosaic jobs. The next optimization decision needs per-command evidence from the same hosted image and source revision. The 21ffb921 regex run is historical motivation only: its 43m SwiftUI/Rust step and 14m53 iOS Flutter step are not a current-main workload baseline.

Timing records are measurements, not pass criteria. Queue time remains separate. No threshold, speed claim, caching, artifact reuse, build profile, SDK eligibility, ordering, parallelism, or backend assertion changes are in scope.

## Current-main command scope

Source is `.github/workflows/ci.yml` at the S15 spec commit's parent. Timing is limited to these two `runner.os == 'macOS'` steps and only when their existing `needs.detect.outputs` conditions select them:

1. **Round-trip Rust engine through standard SwiftUI binding** (`needs_mosaic_swift_runtime`). Time these existing foreground command families, preserving each current command and its arguments:
   - `cargo build` for `mosaic-app-conformance`, `task-mosaic-app`, `engram-mosaic-app`, and `journal-mosaic-app`.
   - `cargo run ... mosaic-compile ... pkg` for the SwiftUI packages `mosaic-app-conformance/package`, TaskApp (native-complete, source-only iOS, and linked Trestle UI-test project), JournalApp (native-complete and linked Journal UI-test project), EngramApp (native-complete and linked Engram UI-test project), Mosaic toolkit, host-slider fixture, and host-navigation-split fixture.
   - `swift build` and `swift build --show-bin-path` for the generated conformance, TaskApp, EngramApp, JournalApp, toolkit, slider, and navigation-split projects. Also time each `swift run` of the generic runtime harness (fresh state, restored state, rejected state, platform-effects variant) and TaskApp runtime harness (fresh and restored state).
   - `build-mosaic-xcframework.sh` for `task-mosaic-app`, `journal-mosaic-app`, and `engram-mosaic-app`.
   - Each existing `xcodebuild ... build` for the source-only TaskApp iOS project, linked TaskApp simulator/device targets, Trestle/Journal/Engram iOS app targets, and host-slider/navigation-split iOS fixtures; and the existing Trestle, Journal, and Engram `xcodebuild test` invocations.

   Labels identify the package/app, fixture, SDK or destination where present, and runtime harness. This avoids merging unlike work into one unlabeled step duration.
2. **Build Trestle, Journal and Engram for iOS with Flutter (UI89 §7)** (both existing SwiftUI and Flutter runtime conditions). For each of the three hard-coded app rows, time the existing `build-mosaic-ios-dylibs.sh`, `build-mosaic-flutter-phone-app.sh ios`, and `mosaic-ios-simulator-gate.sh` calls. Labels identify the package/app (`task-mosaic-app`/`trestle`, `journal-mosaic-app`/`journalapp`, or `engram-mosaic-app`/`engramapp`) and helper phase. The simulator selection, SDK installation, app order, and gate assertions remain unchanged.

The SwiftUI step also has inline Trestle simulator commands and a deliberately backgrounded TaskApp launch probe. Do not time or change the background process lifetime, its sleeps, or its acceptance logic. Existing `xcodebuild test` and foreground helper timings are retained as separate measurements. Simple assertions and file operations (`jq`, `grep`, `test`, `cmp`, `cp`, `mv`) are not instrumented; their output and control flow remain untouched.

## Timing record and shell contract

Use Bash's reserved `time` keyword with `TIMEFORMAT` set immediately before each selected existing command. `TIMEFORMAT` emits one `KILN_TIMING` stderr line containing a fixed phase label and `%R`, `%U`, and `%S` values. The command keeps its exact argv, cwd, environment, input, stdout and stderr; the only extra output is the timing line on stderr after the process finishes. Use Bash syntax available in macOS `/bin/bash` 3.2; do not use GNU `time` flags, `date` polling, command wrappers, a new parent process, or an external timing framework.

Preserve each current shell context exactly. A direct timed command remains a direct timed command under `set -euo pipefail`; a timed command substitution keeps child stdout captured and emits timing on stderr; a timed `xcodebuild | tee` remains that same pipeline with `pipefail`; existing `|| true` clauses and command-substitution `|| exit 1` guards remain in the same positions. No `if` wrapper or function may put a currently fail-fast command into a context where `errexit` is suppressed. Labels must be constant identifiers, with only the loop's fixed app name used as a value.

A lightweight shell regression harness must exercise: a successful command with controlled cwd/environment/argv and byte-identical stdout; a failing direct command with the same exit status and no following marker; a failing producer piped through `tee` under `pipefail` with no following marker; and a timed command substitution whose stdout remains the assigned value while failure status still propagates. Run it with the system Bash on macOS CI (Bash 3.2) and a local Bash. Do not assert elapsed values or timer precision.

## Evidence and review boundaries

Every record must name the actual command phase and app/context; timings for separate commands are not summed and presented as a full-job result. Existing job durations and assertions remain authoritative. This PR is complete when the timing records appear in logs, the shell harness proves the listed semantics, and the same hosted workflows retain their existing gates. A later optimization requires separate same-head measurements and review; S15 itself makes no speed claim.
