# BVM10a — Go build-tool fixture-owned lifecycle custody

**Status:** Proposed source contract for GitHub issue #21237. This document specifies a test-only Linux boundary; it does not implement or qualify it. The old v3 artifact described by the issue is absent from the current local evidence set and its historical digest is not reused.

## Source and issue identity

The reviewed GitHub default-branch head is `e00967474469a0ad57fda82e356e6db972d3ce7f`, tree `cf6263a89d42ed66f2da03385c8ab371d7ede61c`. The proposed path `code/specs/BVM10a-go-build-tool-fixture-custody.md` is absent at that head. The reviewed source tree is identified by this commit. The companion readset and source copies in the local review packet are convenience evidence only; public consumers can verify paths and Git blob identities directly from the base commit. The public contract does not depend on an untracked companion manifest.

Issue [#21237](https://github.com/adhithyan15/coding-adventures/issues/21237) is open, unassigned, and has no comments in the reviewed snapshot. Its body contains a lifecycle subwork outline and acceptance notes, but does not provide a tracked, reviewable spec artifact. The body describes a prior Luna work item; that text alone does not establish a current active owner. The referenced local v3 Markdown file is absent. The issue keeps this work separate from C# issue #20936, the all-language tracker #20869, and the earlier Git fixture issue #21187.

## Scope

The test-only harness shall exercise these six existing test cases, one case per worker invocation:

| Package | Exact selector | Existing fixture and expected assertion |
|---|---|---|
| `code/programs/go/build-tool/internal/executor` | `TestCommandTimeoutBoundsGrandchildHoldingPipe` | Preserve `sleep 60 & echo shell-done`; the test returns promptly with failed status, includes `shell-done`, and explains that the grandchild still held output open. |
| `code/programs/go/build-tool/internal/executor` | `TestCommandTimeoutBoundsEscapedGrandchild` | Preserve `setsid sleep 60 & sleep 60`; the timeout returns promptly with the existing timeout return code. The detached `setsid` sleeper is an expected owned survivor before fixture cleanup and must be recorded and contained. |
| `code/programs/go/build-tool/internal/executor` | `TestCommandTimeoutKillsProcessTree` | Preserve `(sleep 2 && echo alive > survived.txt) & sleep 60`; timeout fails and the marker is absent after the existing delay. |
| `code/programs/go/build-tool/internal/executor` | `TestInterruptKillsRunningCommandGroup` | Preserve the same delayed marker fixture and its existing root-context cancellation assertion; the marker remains absent. |
| `code/programs/go/build-tool` | `TestRunCommandTimeoutFailsHungPackage` | Preserve the exact BUILD text `echo started\nsleep 60\n`; the run returns nonzero within its existing bound and installs the 400 ms timeout. |
| `code/programs/go/build-tool` | `TestRunInterruptExitsNonZero` | Preserve the exact BUILD text `sleep 60\n` and the test’s self-directed SIGINT; `run()` returns 130 and writes `Interrupted`. |

The helper must run each selector independently and fail on an unexpected skip, missing test event, extra selected test, or test-process timeout. The escaped-session case requires Linux `setsid`; absence of that tool is an unavailable prerequisite, not a passing skip. The new helper only qualifies Linux behavior. Existing non-Linux tests and behavior remain separate, with no non-Linux success claim.

The harness shall not change production `run()`, `runWithPackageHasher`, `Executor`, process-group signaling, timeout semantics, output assertions, or fixture command strings. Existing tests remain the behavior under observation. In particular, the non-Windows executor path puts each BUILD shell in its own process group and signals that group; the `setsid` fixture intentionally tests a child outside that group.

## Dedicated test-only process boundary

Run a test-only supervisor as a separate process for each exact selector. Only that supervisor enables Linux `PR_SET_CHILD_SUBREAPER`; normal `go test` invocations and the target worker must not become process-wide subreapers. The supervisor launches a precompiled target test binary directly with exactly one anchored test selector. Compilation is a distinct future phase and is not part of this source-only spec preparation.

The worker uses a private, explicit harness mode with a readiness gate before `m.Run()`. Ordinary test invocations without the private mode take the existing path. Before opening the worker gate, the supervisor verifies and journals the worker PID, PPID, process-group ID, session ID, and Linux process start-time identity. The worker sends a nonce-bound readiness event for the exact fixture command. Before timeout or SIGINT stimulus, the supervisor must observe the expected sleep descendant live under verified command ancestry: the pipe-holder case uses its known background sleeper; cases with a foreground sleep require that foreground PID to differ from the shell leader. For the escaped-session case, verify a distinct foreground sleeper in the command group and the detached sleeper with PID=PGID=SID. Immediately before any cleanup signal, revalidate PID, PPID, process group, session, and start-time identity, allowing only the expected reparenting to the supervisor after adoption. Signal through a stable OS handle bound to the verified process, such as a pidfd, when available. A numeric PID may be used only for the supervisor’s own unreaped direct child, including a verified adopted child. Serialize all waits that can reap that child with signaling, holding exclusive wait ownership continuously from the final identity check through completion of the signal syscall. Refuse the signal and fail closed if identity or this protection is uncertain. Never signal a stale numeric PID. This rule governs supervisor cleanup only; production cancellation remains unchanged. If the shell does not expose required topology, mark unavailable; do not alter fixture text.

Use a separate supervisor-owned fixture root passed through the private harness channel. In harness mode only, the existing test fixture helpers may place their generated package tree under that root and must not register it for early `t.TempDir()` deletion. Ordinary test runs continue to use their current temporary-directory behavior. The supervisor removes the fixture root only after worker completion, descendant accounting, required cleanup, and `wait4` reaching `ECHILD`. This keeps fixture cleanup after process custody has completed.

The supervisor records the target worker’s status and raw stdout/stderr, then accounts for every adopted direct child. At the pre-cleanup deadline, apply the case-specific oracle. Across the six baseline cases, only the escaped-session sleeper may remain live. The pipe-holder sleeper must have been observed live earlier while holding output open and must be dead by this boundary. For the escaped-session case, exactly one detached sleeper must still be live, with PID=PGID=SID and supervisor PPID after adoption. The leader-only-kill mutant has its own live-sibling oracle below.

At the reap deadline, the expected detached sleeper must still be live, with PID=PGID=SID and PPID equal to the supervisor after adoption; record this verified live state before containment. Any other live child, identity mismatch, unexplained wait status, extra child, wait error, or missing receipt is a failed run.

Worker panic, cancellation, missing handshake, and worker timeout are handled by the still-running per-case supervisor: it enters a bounded emergency cleanup phase, records every known owned identity and wait status, and reaches `ECHILD` before releasing the fixture root. The supervisor writes a nonce-bound terminal report to a private handoff outside the removable fixture root using exclusive temporary creation, file fsync, same-directory atomic rename, and directory fsync. The parent verifies the run nonce, source/tool/worker identities, raw-output digests, exit disposition, and report hash, then successfully waits for the supervisor. A missing or invalid report is an infrastructure failure, not an accepted negative. A recognized mutant worker failure is acceptable only when the supervisor exits successfully with a complete terminal report.

The outer runner’s adoption policy remains strict and unchanged. A crash or forced termination of the supervisor itself is an unconditional infrastructure failure. Preserve uncertain fixture evidence and let the existing outer boundary reject any adopted child; do not claim successful containment for supervisor death. The orderly cleanup guarantee applies only while the supervisor and OS remain functioning. A safety deadline or missing state never authorizes a broad PID sweep, process-name match, unrelated process-group kill, or cleanup of an unowned PID.

## Brittle-boundary and mutant controls

A compiled leader-only-kill mutant changes only the Unix cancellation hook to kill the exact live exec.Cmd shell leader. Run it against TestCommandTimeoutKillsProcessTree. The worker must exit 1 on the exact grandchild survived the timeout assertion, while the supervisor exits 0 with a complete terminal report. Within 250 ms of worker exit, inside the 8-second cleanup reserve, perform a nonblocking live-state observation before any cleanup signal. Require the fixture-owned delayed writer to have created exactly the fixture package survived.txt marker with bytes alive plus LF and require a distinct same-group sleep 60 sibling PID, not the shell leader, to be verified live under the original command ancestry. The marker writer may already have exited; record and account for its wait status. The sleep sibling must still be alive. Then clean up only verified live owned identities in a separate bounded phase and reap to ECHILD before removing the fixture root. It must not pass because any test failed, because a process timed out, or because a marker string appeared elsewhere.

Include finite controls for:
1. positive case identity and selector binding;
2. expected `setsid` survivor classification, cleanup, and final `ECHILD`;
3. same-group child absence for timeout and interrupt cases;
4. the leader-only-kill mutation’s named failure and post-failure cleanup;
5. worker panic, cancellation, missing handshake, and worker hang while its supervisor is functioning;
6. stale, truncated, wrong-run, wrong-worker-identity, and mismatched raw-receipt rejection, each with an independent expected result;
7. refusal to signal when PID/start-time/parent/session identity no longer matches; and
8. offline synthetic receipt/adoption rejection for supervisor startup failure, supervisor crash, and an outer boundary seeing an adopted child. These synthetic cases must not launch a real leaking child or accept a crashed supervisor.

Each assertion must have an independent expected result and preserve later rows even if an earlier control fails. A table that aborts at its first failure is not sufficient evidence for the remaining controls. Child state is measured from the owned process/wait boundary, not from a process-name search, empty `/proc/<pid>/task/*/children` file, or coarse polling delay.

## Deadlines, custody, and evidence

Run one selector at a time. Proposed per-role limits are 30 seconds for the worker plus 8 seconds reserved for process cleanup, reaping, fixture cleanup, and receipt finalization; the 38-second role budget begins before worker launch. The future runtime phase has at most 11 serial roles: six baseline selectors, one compiled leader-only-kill negative, and four helper/receipt failure controls. The phase deadline is 480 seconds, including a 20-second final reserve; the remaining 42 seconds cover phase setup and reporting. Compilation is a distinct measured phase. Before every role, derive a monotonic deadline as the minimum of the worker limit and the absolute phase deadline minus cleanup and final reserves; refuse to start if the remaining phase cannot fit that role and all already-reserved work. Supervisor monitoring uses bounded waits and exact completion events rather than the next polling tick.

Bound descendant count to 16 per case, stdout and stderr to 4 MiB each, and the lifecycle journal to 1 MiB. Exceeding a bound is a failed receipt, with bounded cleanup still required. Disk-backed scratch is created exclusively under the supervisor-owned run root. File and process limits for the eventual runtime grant must remain explicit; this source spec does not allocate a Go cache, checkout, or runtime memory budget.

For each case, retain a raw journal with run ID, source and tool pins, selector, argv, cwd, worker identity tuple, observed process identities, event times, exit/signal/wait states, cleanup actions, final `ECHILD` observation, output hashes and actual outer disposition. Publish a PASS receipt only after all required raw outputs are closed, hashed, checked against the literal case oracle, and the fixture root is safely removed. A supervisor error, truncated output, timeout, or uncertain cleanup can never become PASS.

## Boundary and implementation gates

- No helper, harness, mutation, process probe, test, Go command, shell sleep, native command, fuzzing, or coverage run is authorized by this spec-only step.
- This contract is Linux-specific and finite. It does not prove behavior on every kernel, architecture, shell, Go version, or hostile host.
- The lifecycle result does not qualify the full 17-package suite or settle descendant custody for ordinary go test ./... runs. It excludes repository-wide Git-index/maintenance enumeration and test families outside these six selectors. It does not qualify build-tool providers, Warrant, real export, Go-v2 policy, SDK publication, or other language lanes.
- Before implementation, an independent design review must accept the exact helper topology, fixture lifetime, cleanup ownership, and mutation oracle. A Go-focused security review must then review the implemented test-only diff before public code PR. The spec must be committed or merged as a separate public change before helper implementation begins.
