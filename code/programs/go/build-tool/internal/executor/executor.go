// Package executor runs BUILD commands for packages that need rebuilding.
//
// # Parallel execution by levels
//
// The key insight of the build system is that not all packages depend on
// each other. The dependency graph can be partitioned into "levels" where
// packages within the same level have no dependencies on each other. These
// can safely run in parallel.
//
// For example, in a diamond dependency graph A→B, A→C, B→D, C→D:
//
//	Level 0: [A]     — no dependencies, build first
//	Level 1: [B, C]  — depend only on A, can run in parallel
//	Level 2: [D]     — depends on B and C, build last
//
// # Go's concurrency advantage
//
// This is where Go shines. Unlike the Python implementation (which uses
// ThreadPoolExecutor), Go uses goroutines — lightweight user-space threads
// managed by the Go runtime. Goroutines are ~2KB each (vs ~8MB for OS
// threads), so we can spawn thousands without worry.
//
// The pattern: for each level, launch one goroutine per package. A
// semaphore (buffered channel) limits concurrency to maxJobs. A WaitGroup
// ensures we wait for all goroutines in a level before proceeding to the
// next level.
//
// # Failure propagation
//
// If a package fails, all its transitive dependents are marked "dep-skipped".
// A package with a closed platform-unsupported BUILD protocol is reported as
// "unsupported" without invoking a shell; its dependents are marked
// "dep-unsupported". There is no point building something whose dependency is
// broken or unavailable on this platform.
//
// # Progress tracking
//
// The executor accepts an optional progress.Tracker that receives events
// as packages are skipped, started, and finished. This powers a real-time
// progress bar in the terminal. The tracker is nil-safe — all Send calls
// are no-ops when tracker is nil, so callers don't need to guard.
package executor

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"sort"
	"strconv"
	"strings"
	"sync"
	"time"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	progress "github.com/adhithyan15/coding-adventures/code/packages/go/progress-bar"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/buildfile"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/cache"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/logtext"
)

// BuildResult holds the outcome of building a single package.
type BuildResult struct {
	PackageName string  // Qualified name, e.g. "python/logic-gates"
	Status      string  // built, failed, skipped, dep-skipped, unsupported, dep-unsupported, or would-build
	ReasonCode  string  // Stable machine code for unsupported outcomes
	Duration    float64 // Wall-clock seconds spent building
	Stdout      string  // Combined stdout from all BUILD commands
	Stderr      string  // Combined stderr from all BUILD commands
	ReturnCode  int     // Exit code of the last failing command, or 0
	StepsRun    int     // BUILD steps started (the failing step counts as run)
	StepsTotal  int     // BUILD steps in the list that was executed (0 if none ran)
}

// ExecWrapper, when non-empty, is a prefix for every BUILD step's command:
// each step runs as `ExecWrapper... sh -c <line>` (or `... cmd /C <line>` on
// Windows) instead of `sh -c <line>`. It is process state set once by main
// from -exec-wrapper, like PruneLeafCargoTargets. Nil leaves behaviour
// byte-identical to a build without the flag.
//
// The wrapper process, not the BUILD line, receives three extra variables:
//
//	KILN_ACTION      the package path relative to ExecWrapperRepoRoot
//	KILN_STEP        the 0-based index of the step within the package
//	KILN_STEP_COUNT  how many steps the package runs
//
// They are for the wrapper (e.g. `kiln sandbox-exec`, which scrubs them
// before the step runs); a BUILD must never rely on them.
var ExecWrapper []string

// DefaultCommandTimeout is the per-command limit the build tool's
// -command-timeout flag defaults to.
//
// Why 90 minutes: CI's Linux build step is capped at 150 minutes and the
// Windows step at 300. The slowest legitimate package seen on CI runs for
// about 19 minutes, so 90 never kills real work, yet a hung command is cut off
// with an hour or more of the step budget left to print what hung. (The
// incident that motivated this: one `rust/lzw` line hung on Windows and the
// job idled 4h47m until GitHub's 300-minute step limit killed it, with no log
// of which command it was.)
const DefaultCommandTimeout = 90 * time.Minute

// CommandTimeout bounds each BUILD command run by runCommands. The clock is
// per command, not per package. Zero (the zero value, so every existing caller
// and test is unaffected) disables the limit; the CLI installs
// DefaultCommandTimeout unless -command-timeout says otherwise.
var CommandTimeout time.Duration

// commandWaitDelay bounds how long we wait for a command's output pipes to
// close AFTER the command's process has exited or been killed. Without it,
// cmd.Run blocks until EOF, and a background child that inherited stdout keeps
// the pipe open for as long as it lives. A variable so tests can shorten it.
var commandWaitDelay = 5 * time.Second

// RootContext, when set, is the parent of every command's context. main binds
// it to SIGINT/SIGTERM. It matters because each command runs in its own process
// group (see prepareProcessTree), so a terminal Ctrl-C is no longer delivered
// to BUILD children; cancelling this context kills each running command's group
// through the same Cancel path a timeout uses, and commands not yet started
// fail immediately. Nil means context.Background (never cancelled).
var RootContext context.Context

// interruptReturnCode is the status for a command stopped by RootContext:
// 130, the shell convention for death by SIGINT.
const interruptReturnCode = 130

// timeoutReturnCode is the exit status reported for a timed-out command: 124,
// the GNU `timeout(1)` convention, distinct from ordinary BUILD failures.
const timeoutReturnCode = 124

// ExecWrapperRepoRoot is the repository root that KILN_ACTION is relative to.
var ExecWrapperRepoRoot string

var unsupportedBuildCommandRe = regexp.MustCompile(
	`^echo BUILD_TOOL_UNSUPPORTED:([A-Z][A-Z0-9_]{2,63}) -- skipped$`,
)

// unsupportedBuildCode recognizes the complete platform-unsupported protocol.
// It is deliberately closed: exactly one command, no shell operators, and one
// bounded uppercase diagnostic code. The caller does not execute the command;
// the echo-shaped record survives plan serialization while remaining harmless
// to older build-tool readers.
func unsupportedBuildCode(commands []string) (string, bool) {
	if len(commands) != 1 {
		return "", false
	}
	match := unsupportedBuildCommandRe.FindStringSubmatch(strings.TrimSpace(commands[0]))
	if len(match) != 2 {
		return "", false
	}
	return match[1], true
}

// runPackageBuild executes all BUILD commands for a single package.
//
// Commands are run sequentially — each must succeed before the next starts.
// This is because BUILD files are scripts: later commands may depend on
// earlier ones (e.g., "install dependencies" before "run tests").
//
// We use os/exec with shell execution so that BUILD commands can use
// shell features like pipes, redirects, and environment variables.
// On Windows, we use "cmd /C"; on Unix, "sh -c".
func runPackageBuild(pkg discovery.Package, clippy bool) BuildResult {
	start := time.Now()
	if pkg.EvalError != "" {
		return evalFailedResult(pkg)
	}
	if code, ok := unsupportedBuildCode(pkg.BuildCommands); ok {
		return BuildResult{
			PackageName: pkg.Name,
			Status:      "unsupported",
			ReasonCode:  code,
		}
	}

	commands := swiftNativeBuildSystemCommands(clippyGatedCommands(pkg, clippy), runtime.GOOS)
	return runCommands(pkg, commands, start)
}

// The reason codes of a package whose Starlark BUILD gave it nothing to run:
// it did not evaluate, or it declared no target. discovery.Package.EvalError
// begins with the code.
const (
	StarlarkEvalFailed = "STARLARK_EVAL_FAILED"
	StarlarkNoTargets  = "STARLARK_NO_TARGETS"
)

// evalFailedResult is the outcome of such a package: failed, without running
// anything.
func evalFailedResult(pkg discovery.Package) BuildResult {
	code := StarlarkEvalFailed
	if strings.HasPrefix(pkg.EvalError, StarlarkNoTargets+":") {
		code = StarlarkNoTargets
	}
	return BuildResult{
		PackageName: pkg.Name,
		Status:      "failed",
		ReasonCode:  code,
		Stderr:      pkg.EvalError,
		ReturnCode:  1,
	}
}

// RunPackage runs one package's BUILD commands in its directory, stopping at
// the first failure. It consults no cache and runs no dependency: the caller
// (the clean-checkout consumer check, CI-S26) decides what runs before it.
func RunPackage(pkg discovery.Package) BuildResult {
	return runPackageBuild(pkg, false)
}

// swiftNativeBuildSystemCommands pins SwiftPM's legacy ("native") build
// planner on Linux by adding `--build-system native` to every `swift build`,
// `swift test` and `swift run` a BUILD command runs.
//
// # Why
//
// Swift 6.4 (the toolchain GitHub's ubuntu-24.04 image ships) plans builds
// with its new swift-build backend. That planner races: its libdispatch
// manager thread dereferences a bad pointer in `_dispatch_event_loop_drain`
// while another thread reads swift-build's macro tables
// (`SWBMacro.MacroNamespace.lookupMacroDeclaration`), and `swift-package`
// dies with signal 11 before compiling a file. It fails whichever Swift
// package a shard happens to hold, on PRs that touch no Swift:
//
//	swift/ITF  (#17824 shard 5)  during `swift test` planning
//	swift/zip  (#17914 shard 3)  during `swift build -c release` planning,
//	                             after all 36 of its tests had passed
//
// `--build-system native` selects the planner SwiftPM used before
// swift-build, so none of that code runs. macOS and Windows have not shown
// the crash and keep their toolchain's default; so does a command that
// already names a build system.
//
// The rewrite happens here, at run time, so BUILD files, their hashes and
// the scaffold generator stay unchanged, and it is undone by deleting this
// function once a fixed toolchain ships.
func swiftNativeBuildSystemCommands(commands []string, goos string) []string {
	if goos != "linux" {
		return commands
	}
	var out []string
	for i, command := range commands {
		if strings.Contains(command, "--build-system") {
			continue
		}
		rewritten := withNativeSwiftBuildSystem(command)
		if rewritten == command {
			continue
		}
		if out == nil {
			// Copy on first change: the caller's slice may be the package's
			// own BuildCommands, which must not be mutated.
			out = append([]string(nil), commands...)
		}
		out[i] = rewritten
	}
	if out == nil {
		return commands
	}
	return out
}

// withNativeSwiftBuildSystem inserts ` --build-system native` after each
// `swift build`, `swift test` or `swift run` in one shell command line.
//
// A match counts only as a command: `swift` must open the line or follow a
// separator, a space or a path (`xcrun swift`, `&& swift`, `(swift`,
// `/usr/bin/swift`), and the verb
// must end the line or meet a space or a shell terminator. The terminators
// matter. Most Linux BUILDs read
//
//	if command -v xcrun ...; then xcrun swift test; else swift test; fi
//
// so `test` is followed by `;`, not a space. Quotes are not terminators, so
// an echoed "... skipping swift test" stays as written. The boundaries are
// checked by hand, not by the regexp, so neighbours that share a separator
// (`swift test;swift build`) are both found.
func withNativeSwiftBuildSystem(command string) string {
	var b strings.Builder
	last := 0
	for _, loc := range swiftPlanningVerbRe.FindAllStringIndex(command, -1) {
		start, end := loc[0], loc[1]
		if start > 0 && !strings.ContainsRune(" \t;&|(/", rune(command[start-1])) {
			continue
		}
		if end < len(command) && !strings.ContainsRune(" \t\n;&|)", rune(command[end])) {
			continue
		}
		b.WriteString(command[last:end])
		b.WriteString(" --build-system native")
		last = end
	}
	if last == 0 {
		return command
	}
	b.WriteString(command[last:])
	return b.String()
}

// swiftPlanningVerbRe finds the SwiftPM verbs that plan a build; the
// command boundaries around each match are checked by
// withNativeSwiftBuildSystem.
var swiftPlanningVerbRe = regexp.MustCompile(`swift[ \t]+(?:build|test|run)`)

// clippyGatedCommands returns the command list to run for a package. For Rust
// packages under the clippy gate it prepends a `cargo clippy --all-targets --
// -D warnings` step, run from the crate directory so warnings are promoted to
// errors *before* the BUILD commands execute. Non-Rust packages and the
// un-gated path are returned unchanged.
func clippyGatedCommands(pkg discovery.Package, clippy bool) []string {
	if !clippy || pkg.Language != "rust" {
		return pkg.BuildCommands
	}
	step, ok := clippyStepFor(pkg.BuildCommands)
	if !ok {
		return pkg.BuildCommands
	}
	return append([]string{step}, pkg.BuildCommands...)
}

// clippyStepFor derives the clippy command for a Rust package from its resolved
// (platform-selected) BUILD commands, so that clippy runs *exactly where the
// BUILD's own cargo invocation runs* — never on a platform where the crate is
// deliberately skipped.
//
// Three shapes cover every Rust BUILD in the repo:
//
//   - Unconditional cargo (e.g. `cargo test -p bitset`): lint unconditionally.
//   - Platform-guarded cargo (e.g. paint-metal's
//     `if [ "$(uname)" = "Darwin" ]; then cargo test -p paint-metal ...; else echo SKIP; fi`):
//     reuse the *same* condition, `if <cond>; then cargo clippy ...; fi`, so the
//     crate is linted on its native platform and skipped elsewhere.
//   - Pure skip (e.g. paint-vm-direct2d's `echo "SKIP: ... requires Windows"` on
//     non-Windows): no cargo runs here, so no clippy step is emitted. On the
//     crate's native platform its BUILD_windows resolves to unconditional cargo
//     and the first shape applies.
//
// # Why every command is scanned, not just the first
//
// This function used to look at `buildCommands[0]` alone. That silently
// disabled the whole clippy gate for any Rust package whose BUILD opens with a
// *preamble* rather than with cargo — and plenty do:
//
//	set -e
//	export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=rust-lld
//	cargo test --package coding-adventures-sql-planner
//
// (`#!/bin/sh` and `#`-comments are already stripped by the BUILD reader, but
// `set -e`, `export …`, `cd …` and `echo "[pkg] Building…"` are not.) The first
// line is `set -e`, which contains no `cargo `, so the old code returned
// ("", false) and the package was never linted at all — on any platform, on
// any CI leg. `coding-adventures-sql-planner` had a live
// `clippy::manual_is_multiple_of` error sitting on main because of exactly
// this. Scanning the *whole* command list closes that hole: a package is
// linted iff its BUILD runs cargo anywhere.
//
// When both shapes appear, unconditional wins: if any command runs cargo
// unguarded, the crate compiles on this platform, so the lint should not be
// hidden behind some other command's platform guard.
//
// Returns (command, true) when a clippy step should run, or ("", false) when the
// resolved BUILD does not compile the crate on this platform.
func clippyStepFor(buildCommands []string) (string, bool) {
	const clippy = "cargo clippy --all-targets -- -D warnings"

	// A BUILD that runs its own `cargo clippy` owns its lint policy, so the
	// automatic host-target step is not added. The case this exists for is a
	// crate that cannot be compiled for the host at all (os-kernel is a no_std
	// UEFI application: `cargo clippy --all-targets` on the host dies with
	// "unwinding panics are not supported without std"), whose BUILD lints the
	// target it really builds for and the host-buildable lib/tests explicitly,
	// with the same `-D warnings`. The gate is not weakened: the package still
	// has to pass its own clippy steps.
	for _, raw := range buildCommands {
		if runsCargoClippy(raw) {
			return "", false
		}
	}

	guarded := ""
	for _, raw := range buildCommands {
		command := strings.TrimSpace(raw)

		// Platform-guarded: `if <cond>; then <body>; ...`. Reuse <cond> iff the
		// guarded body actually runs cargo on the matching platform. Remember
		// the first such guard but keep scanning — an unconditional cargo later
		// in the list is the stronger signal.
		if strings.HasPrefix(command, "if ") {
			if idx := strings.Index(command, "; then "); idx != -1 && guarded == "" {
				cond := command[len("if "):idx]
				body := command[idx+len("; then "):]
				if runsCargo(body) {
					guarded = fmt.Sprintf("if %s; then %s; fi", cond, clippy)
				}
			}
			continue
		}

		// Unconditional cargo build/test: lint unconditionally.
		if runsCargo(command) {
			return clippy, true
		}
	}

	if guarded != "" {
		return guarded, true
	}

	// No cargo anywhere (e.g. a bare `echo SKIP`): nothing to lint here.
	return "", false
}

// runsCargoClippy reports whether a shell command invokes `cargo clippy`
// (ignoring quoted text, like runsCargo): a `cargo` word immediately followed
// by a `clippy` word.
func runsCargoClippy(command string) bool {
	var unquoted strings.Builder
	quote := rune(0)
	for _, r := range command {
		switch {
		case quote != 0:
			if r == quote {
				quote = 0
			}
		case r == '\'' || r == '"':
			quote = r
			unquoted.WriteByte(' ')
		default:
			unquoted.WriteRune(r)
		}
	}
	fields := strings.FieldsFunc(unquoted.String(), func(r rune) bool {
		return r == ' ' || r == '\t' || r == ';' || r == '&' || r == '|' || r == '(' || r == ')'
	})
	for i := 0; i+1 < len(fields); i++ {
		if fields[i] == "cargo" && fields[i+1] == "clippy" {
			return true
		}
	}
	return false
}

// runsCargo reports whether a shell command actually *invokes* cargo, as
// opposed to merely mentioning it.
//
// The distinction matters because several compile-only crates document their
// manual build command inside an `echo`:
//
//	echo "font-parser-node: compile-only crate (requires Node.js dev headers)"
//	echo "  To build: cargo build -p font-parser-node --release"
//
// A naive `strings.Contains(command, "cargo ")` sees the second line and
// concludes the crate is built here — so it would attach a clippy step to a
// package whose BUILD deliberately builds nothing. That is the mirror image of
// the bug this function exists to prevent, and it would turn CI red for crates
// that CI cannot even link.
//
// The rule: erase every single- and double-quoted span, then look for a bare
// `cargo` word in what remains. Quoted text is data (an echo argument, a commit
// message, a `--message-format` value); unquoted text is the command line.
// This keeps the shapes that genuinely run cargo behind a prefix:
//
//	RUSTDOCFLAGS="-D warnings" cargo doc -p x --no-deps   → env assignment
//	cd "$WORKSPACE" && cargo test --package y             → after `&&`
//
// Shell quoting is far richer than this (escapes, `$(…)`, heredocs), but BUILD
// files in this repo are deliberately simple one-liners, and the failure mode
// is symmetric and visible: a missed cargo means a missing lint step, which is
// what the surrounding tests pin.
func runsCargo(command string) bool {
	var unquoted strings.Builder
	quote := rune(0)
	for _, r := range command {
		switch {
		case quote != 0:
			if r == quote {
				quote = 0
			}
		case r == '\'' || r == '"':
			quote = r
			// Keep a separator so `echo"cargo"` cannot fuse into a word.
			unquoted.WriteByte(' ')
		default:
			unquoted.WriteRune(r)
		}
	}

	for _, field := range strings.FieldsFunc(unquoted.String(), func(r rune) bool {
		return r == ' ' || r == '\t' || r == ';' || r == '&' || r == '|' || r == '(' || r == ')'
	}) {
		if field == "cargo" {
			return true
		}
	}
	return false
}

// runCommands executes an explicit command list for a package sequentially,
// stopping at the first failure. It is shared by the plain build path and the
// clippy-gated path (which prepends a `cargo clippy` command).
func runCommands(pkg discovery.Package, commands []string, start time.Time) BuildResult {
	var allStdout, allStderr []string

	for i, command := range commands {
		cmd := shellCommand(command)
		if len(ExecWrapper) > 0 {
			cmd = wrapCommand(cmd, ExecWrapper)
			cmd.Env = wrapperEnv(os.Environ(), execWrapperAction(pkg), i, len(commands))
		}
		cmd.Dir = pkg.Path

		var stdout, stderr strings.Builder
		cmd.Stdout = &stdout
		cmd.Stderr = &stderr

		stepStart := time.Now()
		timed, cancel := boundCommand(cmd, CommandTimeout)
		err := timed.Run()
		timedOut := timed.ctxErr() == context.DeadlineExceeded
		interrupted := timed.ctxErr() == context.Canceled
		if err != nil && errors.Is(err, exec.ErrWaitDelay) && !timedOut && !interrupted {
			// Exited cleanly but a descendant still holds the pipe: kill the
			// leftover group so it cannot outlive the build.
			_ = killProcessTree(timed.Cmd)
		}
		cancel()
		allStdout = append(allStdout, stdout.String())
		allStderr = append(allStderr, stderr.String())

		if err != nil {
			elapsed := time.Since(start).Seconds()
			exitCode := 1
			stepsRun := i + 1
			if interrupted {
				exitCode = interruptReturnCode
				allStderr = append(allStderr, fmt.Sprintf(
					"%s: command %d of %d `%s` interrupted by signal after %s; killed its process tree\n",
					pkg.Name, i+1, len(commands), command, time.Since(stepStart).Round(100*time.Millisecond)))
			} else if timedOut {
				// A timeout is a failure, never a pass or a skip, and the
				// message goes AFTER the buffered output so it is the last
				// thing a reader sees.
				exitCode = timeoutReturnCode
				allStderr = append(allStderr, formatTimeoutMessage(
					pkg.Name, i+1, len(commands), command, CommandTimeout, time.Since(stepStart)))
			} else if errors.Is(err, exec.ErrWaitDelay) {
				// The command itself succeeded, but a child it left behind
				// still holds the output pipe. Without WaitDelay this would
				// have hung the build; report it rather than hide it.
				allStderr = append(allStderr, fmt.Sprintf(
					"%s: command %d of %d `%s` exited but left a background process still holding its output open; gave up waiting after %s\n",
					pkg.Name, i+1, len(commands), command, commandWaitDelay))
			} else if exitErr, ok := err.(*exec.ExitError); ok {
				exitCode = exitErr.ExitCode()
			} else {
				// The process never started (e.g. the wrapper cannot be
				// executed): this step did not run.
				stepsRun = i
				allStderr = append(allStderr, "failed to start step: "+err.Error()+"\n")
			}
			return BuildResult{
				PackageName: pkg.Name,
				Status:      "failed",
				Duration:    elapsed,
				Stdout:      strings.Join(allStdout, ""),
				Stderr:      strings.Join(allStderr, ""),
				ReturnCode:  exitCode,
				StepsRun:    stepsRun,
				StepsTotal:  len(commands),
			}
		}
	}

	elapsed := time.Since(start).Seconds()
	return BuildResult{
		PackageName: pkg.Name,
		Status:      "built",
		Duration:    elapsed,
		Stdout:      strings.Join(allStdout, ""),
		Stderr:      strings.Join(allStderr, ""),
		ReturnCode:  0,
		StepsRun:    len(commands),
		StepsTotal:  len(commands),
	}
}

// formatTimeoutMessage is the stderr line appended to a package's output when a
// command exceeds CommandTimeout. It names everything needed to find the hang
// from the log alone: the package, which command (1-based) and its text, the
// limit, and how long it actually ran.
func formatTimeoutMessage(pkgName string, index, total int, command string, limit, elapsed time.Duration) string {
	return fmt.Sprintf(
		"%s: command %d of %d `%s` timed out after %s (limit %s); killed its process tree\n",
		pkgName, index, total, command, elapsed.Round(100*time.Millisecond), limit)
}

// timedCmd is an exec.Cmd together with the context that bounds it, so the
// caller can ask afterwards whether the deadline (rather than the command)
// ended the run.
type timedCmd struct {
	*exec.Cmd
	ctx context.Context
}

func (c *timedCmd) ctxErr() error {
	if c.ctx == nil {
		return nil
	}
	return c.ctx.Err()
}

// boundCommand returns cmd bounded by limit and by RootContext (no limit and
// no root context: not bounded, cmd returned as is). Three pieces cooperate:
//
//   - exec.CommandContext arms a timer; when it fires, cmd.Cancel runs.
//   - cmd.Cancel (killProcessTree) kills the shell AND its descendants, not
//     just the shell, since the descendants are what actually hang.
//   - cmd.WaitDelay bounds the wait for the output pipes after that, so a
//     grandchild that escaped the kill (or a daemon the line left behind)
//     cannot keep Run blocked.
//
// exec.Cmd cannot be given a context after construction, and the command may
// already have been rebuilt by wrapCommand, so this clones it field by field.
func boundCommand(cmd *exec.Cmd, limit time.Duration) (*timedCmd, context.CancelFunc) {
	parent := RootContext
	if parent == nil {
		parent = context.Background()
	}
	if limit <= 0 && RootContext == nil {
		return &timedCmd{Cmd: cmd}, func() {}
	}
	var ctx context.Context
	var cancel context.CancelFunc
	if limit > 0 {
		ctx, cancel = context.WithTimeout(parent, limit)
	} else {
		ctx, cancel = context.WithCancel(parent)
	}
	clone := exec.CommandContext(ctx, cmd.Path, cmd.Args[1:]...)
	clone.Path = cmd.Path
	clone.Args = cmd.Args
	clone.Env = cmd.Env
	clone.Dir = cmd.Dir
	clone.Stdout = cmd.Stdout
	clone.Stderr = cmd.Stderr
	clone.SysProcAttr = cmd.SysProcAttr
	prepareProcessTree(clone)
	clone.Cancel = func() error { return killProcessTree(clone) }
	clone.WaitDelay = commandWaitDelay
	return &timedCmd{Cmd: clone, ctx: ctx}, cancel
}

// EffectiveStepLines returns exactly the lines the executor runs for pkg's
// BUILD steps (with -clippy off, as when recording): the BUILD lines after
// the executor's deterministic rewrites (the Swift native build-system pin,
// and the Windows inline-env rewrite on Windows). A wrapper receives these,
// not the raw BUILD lines, so a recipe comparison (KILN04 stage 3b) must use
// them. The rewrites are a function of the line and the build-tool source.
func EffectiveStepLines(pkg discovery.Package) []string {
	return effectiveStepLinesForOS(pkg, runtime.GOOS)
}

func effectiveStepLinesForOS(pkg discovery.Package, goos string) []string {
	lines := swiftNativeBuildSystemCommands(pkg.BuildCommands, goos)
	out := make([]string, len(lines))
	for i, l := range lines {
		if goos == "windows" {
			l = rewriteInlineEnvPrefixForWindows(l)
		}
		out[i] = l
	}
	return out
}

// wrapCommand rebuilds cmd so it runs behind the wrapper argv: the process
// started is wrapper[0], with wrapper[1:] followed by the shell command's
// own argv (`sh -c <line>`, or `cmd /C <line>`). The BUILD line is passed
// through unchanged as the last argument. On Windows the raw command line
// override of the unwrapped command no longer applies (the wrapper is the
// process Windows launches), so the arguments take Go's standard quoting.
func wrapCommand(cmd *exec.Cmd, wrapper []string) *exec.Cmd {
	args := make([]string, 0, len(wrapper)-1+len(cmd.Args))
	args = append(args, wrapper[1:]...)
	args = append(args, cmd.Args...)
	return exec.Command(wrapper[0], args...)
}

// execWrapperAction is the KILN_ACTION value for pkg: its path relative to
// the repository root, with forward slashes.
func execWrapperAction(pkg discovery.Package) string {
	if ExecWrapperRepoRoot != "" {
		if rel, err := filepath.Rel(ExecWrapperRepoRoot, pkg.Path); err == nil {
			return filepath.ToSlash(rel)
		}
	}
	return filepath.ToSlash(pkg.Path)
}

// wrapperEnv returns base plus the KILN_* variables for one step. Any
// KILN_ACTION, KILN_STEP or KILN_STEP_COUNT already in base is dropped so the
// wrapper never sees a stale or forged value from the caller's environment.
func wrapperEnv(base []string, action string, step, count int) []string {
	env := make([]string, 0, len(base)+3)
	for _, kv := range base {
		if strings.HasPrefix(kv, "KILN_ACTION=") ||
			strings.HasPrefix(kv, "KILN_STEP=") ||
			strings.HasPrefix(kv, "KILN_STEP_COUNT=") {
			continue
		}
		env = append(env, kv)
	}
	return append(env,
		"KILN_ACTION="+action,
		"KILN_STEP="+strconv.Itoa(step),
		"KILN_STEP_COUNT="+strconv.Itoa(count),
	)
}

// shellCommand returns an exec.Cmd that runs the given command string in
// the platform-appropriate shell. On Windows this is "cmd /C command"; on
// Unix (macOS, Linux) it is "sh -c command".
//
// This is the same approach used by the Rust build tool (which uses
// cfg!(target_os = "windows") to select between cmd and sh). Python's
// subprocess.run(shell=True) and Node's child_process.exec() handle this
// automatically, but Go requires explicit selection.
func shellCommand(command string) *exec.Cmd {
	return shellCommandForOS(command, runtime.GOOS)
}

// shellCommandForOS is the testable version of shellCommand that accepts
// an explicit OS name. This allows tests to verify Windows behavior on
// non-Windows hosts.
func shellCommandForOS(command string, goos string) *exec.Cmd {
	if goos == "windows" {
		command = rewriteInlineEnvPrefixForWindows(command)
		cmd := exec.Command("cmd", "/C", command)
		// See executor_windows.go: this overrides the actual command line
		// used to launch the process so cmd.exe receives it unescaped,
		// while cmd.Args above stays intact for callers/tests.
		setRawWindowsCmdLine(cmd, command)
		return cmd
	}
	return exec.Command("sh", "-c", command)
}

// inlineEnvPrefixPattern matches a POSIX inline environment-variable prefix
// — `VAR=value command...` or `VAR="value" command...` — followed by a
// command. A double-quoted value may contain spaces (that's the point of
// quoting it, e.g. `RUSTDOCFLAGS="-D warnings"`) but not `$`, backticks, or
// another `"`, since those mean the value isn't a plain string. A bare
// (unquoted) value may contain none of those either, plus no whitespace
// (unquoted whitespace is where the value ends and the command begins).
// Either way, `&`, `|`, `;`, parens, and `<`/`>` are excluded from the
// value: those are shell control-flow/redirection characters with no
// single cmd.exe translation, and every BUILD file in this repo using one
// of those shapes already carries a hand-written BUILD_windows override
// (see readLines's own doc comment on `set -e` for the parallel case:
// don't guess at a translation cmd.exe can't express).
var inlineEnvPrefixPattern = regexp.MustCompile(
	`^([A-Za-z_][A-Za-z0-9_]*)=(?:"([^"$` + "`" + `&|;()<>]*)"|([^"$` + "`" + `&|;()<>\s]+))\s+(\S.*)$`,
)

// chainedAssignmentPattern matches a second leading `VAR=` at the start of
// what rewriteInlineEnvPrefixForWindows already isolated as "the rest of
// the command" (e.g. `DOTNET_CLI_HOME=$HOME dotnet test` inside
// `DOTNET_SKIP...=1 DOTNET_CLI_HOME=$HOME dotnet test`). Two prefixes
// stacked like this only mean "set both, then run the command" in POSIX
// shells — cmd.exe's `set` can express that too (two `set ... &&` in a
// row), but only correctly if EVERY assignment in the chain is itself
// translatable, and by the time this file is walking a second assignment
// it has already committed to treating the first `\s+` as the split point
// between name and command. Getting that ambiguous rather than silently
// mistranslating: bail out and let cmd.exe's existing (correct) rejection
// stand, matching every other multi-assignment BUILD line's reliance on a
// hand-written BUILD_windows override.
var chainedAssignmentPattern = regexp.MustCompile(`^[A-Za-z_][A-Za-z0-9_]*=`)

// rewriteInlineEnvPrefixForWindows translates a simple POSIX inline
// environment-variable prefix into cmd.exe's equivalent, so a BUILD line
// like `RUSTDOCFLAGS="-D warnings" cargo doc -p widget --no-deps` — which
// runs fine under `sh -c` but is a syntax error to `cmd /C` (cmd has no
// notion of "set this variable for just the following command") — becomes
// `set "RUSTDOCFLAGS=-D warnings"&& cargo doc -p widget --no-deps`. `set`
// inside one `cmd /C` invocation only affects that invocation's own
// environment, which already matches the POSIX prefix's scope: each
// BuildCommands line is its own separate process (see runCommands' doc
// comment), so there is nothing for the variable to leak into either way.
// Lines that don't match inlineEnvPrefixPattern, or whose "rest" is itself
// another assignment, are returned unchanged — cmd.exe will still reject
// anything more complex, exactly as it did before this function existed,
// which is the correct outcome for a shape this translation can't safely
// express.
//
// Known limitation, not currently reached by any BUILD file in this repo:
// cmd.exe expands a literal `%NAME%` inside a command line (including
// inside `set "..."`'s own quotes) before `set` ever runs, so a value
// containing `%` would not round-trip byte-for-byte the way it does under
// `sh -c`. None of the values this rewrite has ever been exercised against
// contain `%`; if one ever does, that BUILD line needs the same treatment
// as every other unrewritable shape here — a hand-written BUILD_windows
// override, not a guess bolted onto this regex.
func rewriteInlineEnvPrefixForWindows(command string) string {
	idx := inlineEnvPrefixPattern.FindStringSubmatchIndex(command)
	if idx == nil {
		return command
	}
	name := command[idx[2]:idx[3]]
	// Exactly one of the quoted-value group (2) or bare-value group (3)
	// participated in the match — a -1 start index means that alternative
	// wasn't taken. Reading the group that lost is what would make
	// `VAR=""` (a legal, empty value) indistinguishable from "no value
	// captured"; indices avoid that ambiguity FindStringSubmatch cannot.
	var value string
	if idx[4] >= 0 {
		value = command[idx[4]:idx[5]] // quoted: `VAR="value"`
	} else {
		value = command[idx[6]:idx[7]] // bare: `VAR=value`
	}
	rest := command[idx[8]:idx[9]]
	if chainedAssignmentPattern.MatchString(rest) {
		return command
	}
	return `set "` + name + `=` + value + `"&& ` + rest
}

// RewriteInlineEnvPrefixForWindows exposes rewriteInlineEnvPrefixForWindows
// to the validator, so the -validate-build-files check can ask "would this
// shared BUILD line still start a command with `VAR=` after the Windows
// rewrite?" using exactly the translation the executor applies, rather than a
// second copy of the regex that could drift from it.
func RewriteInlineEnvPrefixForWindows(command string) string {
	return rewriteInlineEnvPrefixForWindows(command)
}

// PruneLeafCargoTargets makes ExecuteBuilds delete a package's own
// generated build output -- a Cargo `target/` or an npm `node_modules/` --
// once the package has finished building (pass or fail), when nothing in the
// graph depends on it.
//
// CI's main full build runs every package on one runner, and each Mosaic
// package and Rust program is its own Cargo workspace that compiles its whole
// dependency tree into its own `target/`. Kept to the end, those directories
// filled the runner's disk part-way through a shard: "No space left on
// device" and linker bus errors killed shards 5, 6 and 12 on every main run
// (X-7). A leaf's `target/` is read by nothing after its own build, so it can
// go as soon as the build has reported.
//
// `node_modules/` is the same story one language over. Every TypeScript
// package installs its own, and on PR #17759's first measured run they were
// 21 GB of shard 8's disk, the largest single consumer, at 90% full. A
// dependent resolves its `file:` dependencies' imports through *their*
// `node_modules`, which is why only leaves are pruned.
//
// Only `<package>/target` beside a `Cargo.toml` and `<package>/node_modules`
// beside a `package.json` are removed, so a member of a shared workspace
// (whose output lives in the workspace root) is never touched. A symlinked
// directory is never followed. A package with dependents keeps its output,
// because a dependent may read it (a staged cdylib, say). The prune runs
// while the package still holds its resource locks, so a BUILD that `cd`s
// into this package cannot race it. Off by default; main's full build turns
// it on with -prune-leaf-targets.
var PruneLeafCargoTargets bool

// leafBuildOutputs pairs the manifest that proves a directory is a
// toolchain's own generated output with that directory.
var leafBuildOutputs = []struct{ manifest, output string }{
	{"Cargo.toml", "target"},
	{"package.json", "node_modules"},
}

// removeAll deletes a pruned directory. A test replaces it to see the warning.
var removeAll = os.RemoveAll

// pruneLeafCargoTarget applies the rule PruneLeafCargoTargets describes to
// one package that has just finished building.
func pruneLeafCargoTarget(pkg discovery.Package, graph *directedgraph.Graph) {
	if successors, err := graph.Successors(pkg.Name); err != nil || len(successors) > 0 {
		return
	}
	for _, pair := range leafBuildOutputs {
		if _, err := os.Stat(filepath.Join(pkg.Path, pair.manifest)); err != nil {
			continue
		}
		output := filepath.Join(pkg.Path, pair.output)
		if info, err := os.Lstat(output); err != nil || !info.IsDir() {
			continue
		}
		if err := removeAll(output); err != nil {
			fmt.Fprintf(os.Stderr, "Warning: could not prune %s: %v\n", logtext.Inert(output), logtext.Inert(err.Error()))
		}
	}
}

// ExecuteBuilds runs BUILD commands for packages respecting dependency order.
//
// This is the main orchestrator. It:
//  1. Gets independent_groups from the dependency graph
//  2. For each level, determines which packages need building
//  3. Skips packages whose deps failed ("dep-skipped")
//  4. Skips packages whose hashes haven't changed ("skipped")
//  5. In dry-run mode, marks packages as "would-build"
//  6. Otherwise, launches goroutines with semaphore-limited concurrency
//  7. Updates the cache after each build
//  8. Sends progress events to the tracker (if non-nil)
//
// The function returns a map from package name to BuildResult.
func ExecuteBuilds(
	packages []discovery.Package,
	graph *directedgraph.Graph,
	buildCache *cache.BuildCache,
	packageHashes map[string]string,
	depsHashes map[string]string,
	force bool,
	dryRun bool,
	maxJobs int,
	affectedSet map[string]bool,
	tracker *progress.Tracker,
	clippy bool,
) map[string]BuildResult {
	// Build a lookup from name to Package for quick access.
	pkgByName := make(map[string]discovery.Package)
	pathToPkg := make(map[string]string, len(packages))
	for _, p := range packages {
		pkgByName[p.Name] = p
		pathToPkg[filepath.Clean(p.Path)] = p.Name
	}
	resourceLocker := newBuildResourceLocker()

	// Get the parallel execution levels from the dependency graph.
	groups, err := graph.IndependentGroups()
	if err != nil {
		// Cycle detected — return an error result for all packages.
		results := make(map[string]BuildResult)
		for _, pkg := range packages {
			results[pkg.Name] = BuildResult{
				PackageName: pkg.Name,
				Status:      "failed",
				Stderr:      fmt.Sprintf("cycle detected in dependency graph: %v", err),
				ReturnCode:  1,
			}
		}
		return results
	}

	results := make(map[string]BuildResult)
	var resultsMu sync.Mutex // protects results map

	failedPackages := make(map[string]bool)
	var failedMu sync.Mutex // protects failedPackages
	unsupportedPackages := make(map[string]bool)

	for _, level := range groups {
		// Determine what to build in this level.
		var toBuild []discovery.Package

		for _, name := range level {
			pkg, ok := pkgByName[name]
			if !ok {
				continue
			}
			unsupportedCode, selfUnsupported := unsupportedBuildCode(pkg.BuildCommands)

			// Check if any dependency of this package failed.
			// In our graph, edge A→B means B depends on A. So B's deps
			// are its predecessors. We check if any predecessor (transitively)
			// has failed.
			depFailed := false
			depUnsupported := false
			preds := collectTransitivePredecessors(name, graph)
			failedMu.Lock()
			for dep := range preds {
				if failedPackages[dep] {
					depFailed = true
					break
				}
				if unsupportedPackages[dep] {
					depUnsupported = true
				}
			}
			failedMu.Unlock()

			// Its own broken BUILD is reported even below a failed dependency.
			selfBroken := pkg.EvalError != ""
			if depFailed && !selfUnsupported && !selfBroken {
				resultsMu.Lock()
				results[name] = BuildResult{
					PackageName: name,
					Status:      "dep-skipped",
				}
				resultsMu.Unlock()
				tracker.Send(progress.Event{Type: progress.Skipped, Name: name})
				continue
			}
			if depUnsupported && !selfUnsupported && !selfBroken {
				resultsMu.Lock()
				results[name] = BuildResult{
					PackageName: name,
					Status:      "dep-unsupported",
					ReasonCode:  "DEPENDENCY_UNSUPPORTED",
				}
				resultsMu.Unlock()
				unsupportedPackages[name] = true
				tracker.Send(progress.Event{Type: progress.Skipped, Name: name})
				continue
			}

			// Check if the package is in the affected set (git-diff mode).
			// If affectedSet is non-nil, it takes priority over cache.
			if affectedSet != nil && !affectedSet[name] {
				resultsMu.Lock()
				results[name] = BuildResult{
					PackageName: name,
					Status:      "skipped",
				}
				resultsMu.Unlock()
				tracker.Send(progress.Event{Type: progress.Skipped, Name: name})
				continue
			}

			// Check if the package needs building (cache fallback).
			pkgHash := packageHashes[name]
			depHash := depsHashes[name]

			if affectedSet == nil && !force && !buildCache.NeedsBuild(name, pkgHash, depHash) {
				resultsMu.Lock()
				results[name] = BuildResult{
					PackageName: name,
					Status:      "skipped",
				}
				resultsMu.Unlock()
				tracker.Send(progress.Event{Type: progress.Skipped, Name: name})
				continue
			}

			// Selected to run, and cannot: fail it here so that a dry run
			// says so too, and its dependents do not run.
			if selfBroken {
				resultsMu.Lock()
				results[name] = evalFailedResult(pkg)
				resultsMu.Unlock()
				failedMu.Lock()
				failedPackages[name] = true
				failedMu.Unlock()
				if !dryRun {
					buildCache.Record(name, pkgHash, depHash, "failed")
				}
				tracker.Send(progress.Event{Type: progress.Skipped, Name: name})
				continue
			}

			if selfUnsupported {
				resultsMu.Lock()
				results[name] = BuildResult{
					PackageName: name,
					Status:      "unsupported",
					ReasonCode:  unsupportedCode,
				}
				resultsMu.Unlock()
				unsupportedPackages[name] = true
				tracker.Send(progress.Event{Type: progress.Skipped, Name: name})
				continue
			}

			if dryRun {
				resultsMu.Lock()
				results[name] = BuildResult{
					PackageName: name,
					Status:      "would-build",
				}
				resultsMu.Unlock()
				tracker.Send(progress.Event{Type: progress.Skipped, Name: name})
				continue
			}

			toBuild = append(toBuild, pkg)
		}

		if len(toBuild) == 0 || dryRun {
			continue
		}

		// Execute this level in parallel using goroutines + semaphore.
		//
		// The semaphore pattern: a buffered channel acts as a counting
		// semaphore. Each goroutine sends to the channel before starting
		// work (acquiring the semaphore) and receives after finishing
		// (releasing it). If the channel is full, the goroutine blocks
		// until another finishes.
		workers := maxJobs
		if workers <= 0 {
			workers = len(toBuild)
			if workers > 8 {
				workers = 8
			}
		}

		semaphore := make(chan struct{}, workers)
		var wg sync.WaitGroup

		for _, pkg := range toBuild {
			wg.Add(1)
			go func(p discovery.Package) {
				defer wg.Done()
				semaphore <- struct{}{}        // acquire
				defer func() { <-semaphore }() // release
				releaseResources := resourceLocker.Acquire(
					buildResourceKeys(p, pathToPkg),
					buildReadResourceKeys(p, pathToPkg),
				)
				defer releaseResources()

				// The bar prints these names on standard error. Skipped events
				// are only counted, so their names need no escaping.
				tracker.Send(progress.Event{Type: progress.Started, Name: logtext.Inert(p.Name)})
				result := runPackageBuild(p, clippy)
				tracker.Send(progress.Event{Type: progress.Finished, Name: logtext.Inert(p.Name), Status: result.Status})
				if PruneLeafCargoTargets {
					pruneLeafCargoTarget(p, graph)
				}

				resultsMu.Lock()
				results[p.Name] = result
				resultsMu.Unlock()

				// Update the cache based on the result.
				if result.Status == "built" {
					buildCache.Record(
						p.Name,
						packageHashes[p.Name],
						depsHashes[p.Name],
						"success",
					)
				} else if result.Status == "failed" {
					failedMu.Lock()
					failedPackages[p.Name] = true
					failedMu.Unlock()
					buildCache.Record(
						p.Name,
						packageHashes[p.Name],
						depsHashes[p.Name],
						"failed",
					)
				}
			}(pkg)
		}

		wg.Wait()
	}

	return results
}

// collectTransitivePredecessors walks backwards through the graph from
// the given node, collecting all nodes it transitively depends on.
func collectTransitivePredecessors(node string, graph *directedgraph.Graph) map[string]bool {
	visited := make(map[string]bool)

	preds, err := graph.Predecessors(node)
	if err != nil {
		return visited
	}

	queue := make([]string, len(preds))
	copy(queue, preds)
	for _, p := range preds {
		visited[p] = true
	}

	for len(queue) > 0 {
		current := queue[0]
		queue = queue[1:]

		morePreds, err := graph.Predecessors(current)
		if err != nil {
			continue
		}
		for _, pred := range morePreds {
			if !visited[pred] {
				visited[pred] = true
				queue = append(queue, pred)
			}
		}
	}

	return visited
}

// maxManifestBytes bounds a package.json read. Real manifests in this repo
// are a few KB; anything past 4 MB is not a manifest we need to parse.
const maxManifestBytes = 4 << 20

var relPathRe = regexp.MustCompile(`(?:\.\.?[/\\][^ \t\r\n"'&|;()]+)+`)

// buildResourceLocker hands out one RWMutex per resource key.
//
// Two kinds of access are distinguished, and the distinction is what makes
// this affordable (see B07). A package whose BUILD text names `../X` runs an
// install *into* X, which `npm ci` begins by deleting — that is a WRITE and
// must be exclusive. A package that merely resolves `file:`-linked imports
// out of X needs X to sit still for the duration, but does not mind other
// readers — that is a READ and may be shared.
//
// Using exclusive locks for both would be a cure worse than the disease:
// `typescript/directed-graph` is read by 232 packages, so an exclusive lock
// per reader would serialise nearly the whole TypeScript tree.
type buildResourceLocker struct {
	mu    sync.Mutex
	locks map[string]*sync.RWMutex
}

func newBuildResourceLocker() *buildResourceLocker {
	return &buildResourceLocker{locks: make(map[string]*sync.RWMutex)}
}

// Acquire takes write locks on writeKeys and read locks on readKeys,
// returning a release function.
//
// Both sets are merged into ONE sorted sequence before anything is taken.
// That total order is what makes multi-key acquisition deadlock-free: two
// goroutines with overlapping key sets always contend in the same direction.
// A key present in both sets is taken for writing only — the stronger claim
// subsumes the weaker, and taking both would self-deadlock on a non-reentrant
// RWMutex.
func (l *buildResourceLocker) Acquire(writeKeys, readKeys []string) func() {
	exclusive := make(map[string]bool, len(writeKeys))
	for _, k := range writeKeys {
		exclusive[k] = true
	}

	ordered := make([]string, 0, len(writeKeys)+len(readKeys))
	seen := make(map[string]bool, len(writeKeys)+len(readKeys))
	for _, k := range append(append([]string{}, writeKeys...), readKeys...) {
		if !seen[k] {
			seen[k] = true
			ordered = append(ordered, k)
		}
	}

	if len(ordered) == 0 {
		return func() {}
	}

	sort.Strings(ordered)
	held := make([]func(), 0, len(ordered))
	for _, key := range ordered {
		lock := l.lockFor(key)
		if exclusive[key] {
			lock.Lock()
			held = append(held, lock.Unlock)
		} else {
			lock.RLock()
			held = append(held, lock.RUnlock)
		}
	}

	return func() {
		for i := len(held) - 1; i >= 0; i-- {
			held[i]()
		}
	}
}

func (l *buildResourceLocker) lockFor(key string) *sync.RWMutex {
	l.mu.Lock()
	defer l.mu.Unlock()

	lock, ok := l.locks[key]
	if !ok {
		lock = &sync.RWMutex{}
		l.locks[key] = lock
	}
	return lock
}

// buildReadResourceKeys returns the packages whose `node_modules` this
// package's build READS but never writes.
//
// The need for this is not visible in BUILD text. `code/sites/blog/BUILD` is
// `npm install --silent && npm run clean && ...` and names no relative path
// at all, yet `npm run clean` runs `forme` under tsx, and tsx resolves a
// chain of `file:`-linked imports (forme-cli -> cli-builder -> state-machine
// -> directed-graph). Node resolves a linked package's imports from its REAL
// path, so every directory along that chain must have a populated
// `node_modules` at that instant — while 113 other BUILD files are entitled
// to run `npm ci` into one of them, which starts by deleting it.
//
// The closure walked here is the same one forme-cli/bin/bootstrap.mjs
// computes for its install ordering: `file:` specifiers in dependencies,
// devDependencies, optionalDependencies and peerDependencies, followed
// transitively.
//
// Scope is deliberately npm-only. This is a `node_modules` problem; other
// ecosystems' shared state is covered by the `global:` keys above.
func buildReadResourceKeys(pkg discovery.Package, pathToPkg map[string]string) []string {
	if !usesNodeModules(pkg) {
		return nil
	}

	found := make(map[string]bool)
	visited := make(map[string]bool)
	var walk func(dir string)
	walk = func(dir string) {
		if visited[dir] {
			return
		}
		visited[dir] = true

		for _, target := range fileDependencyDirs(dir) {
			// Only ever step into a directory the discovery pass already
			// identified as a package. A `file:` specifier is just text from
			// a manifest, so "file:../../../../etc" resolves happily outside
			// the checkout; confining the walk to known packages means a
			// hostile or simply wrong specifier can neither send us
			// traversing the filesystem nor point the read below at an
			// arbitrary path. Nothing is lost: a file: dependency that is not
			// a discovered package has no BUILD, so nothing can reinstall
			// into it and there is no lock worth taking.
			name, known := pathToPkg[target]
			if !known {
				continue
			}
			if name != pkg.Name {
				found[name] = true
			}
			walk(target)
		}
	}
	walk(filepath.Clean(pkg.Path))

	keys := make([]string, 0, len(found))
	for name := range found {
		keys = append(keys, name)
	}
	sort.Strings(keys)
	return keys
}

// nodeToolRe matches a BUILD command that drives a Node package manager or
// runner, as a whole word so `npmlike-thing` does not match.
//
// The list is wider than `npm` on purpose. The directory at risk is
// `node_modules`, and anything that installs into it or resolves imports out
// of it is exposed -- a package driving `tsx` or `pnpm` directly is in the
// same position as one driving `npm`, and gating on `npm ` alone would leave
// it taking no read locks at all.
var nodeToolRe = regexp.MustCompile(`(^|[ 	;&|(])(npm|npx|pnpm|yarn|tsx|vite|vitest|node)([ 	]|$)`)

// usesNodeModules reports whether any BUILD command drives a Node tool, and
// so could install into or resolve out of a shared node_modules. Packages
// that touch none cannot participate in the race.
func usesNodeModules(pkg discovery.Package) bool {
	for _, command := range pkg.BuildCommands {
		if nodeToolRe.MatchString(command) {
			return true
		}
	}
	return false
}

// fileDependencyDirs reads one package.json and returns the absolute
// directories named by its `file:` dependency specifiers.
//
// A missing or malformed package.json yields nothing rather than an error:
// key derivation runs for every package on every build, and a package
// without a readable manifest simply has no file: links to protect.
func fileDependencyDirs(dir string) []string {
	// Reject anything that is not a plain, plausibly-sized file BEFORE
	// reading it. This runs inside the build goroutine, after a semaphore
	// slot has been taken, so a read that never returns does not just fail
	// one package -- it burns a worker slot and the level's WaitGroup never
	// completes, hanging the build until CI kills the job. A package.json
	// symlinked to /dev/zero reads without EOF, and a FIFO blocks forever;
	// Lstat rejects the symlink without following it and rejects the FIFO
	// outright.
	path := filepath.Join(dir, "package.json")
	info, err := os.Lstat(path)
	if err != nil || !info.Mode().IsRegular() || info.Size() > maxManifestBytes {
		return nil
	}

	// Bounded again on the open file, in case the name was swapped since.
	raw, err := buildfile.Read(dir, "package.json", maxManifestBytes)
	if err != nil {
		return nil
	}

	var manifest struct {
		Dependencies         map[string]string `json:"dependencies"`
		DevDependencies      map[string]string `json:"devDependencies"`
		OptionalDependencies map[string]string `json:"optionalDependencies"`
		PeerDependencies     map[string]string `json:"peerDependencies"`
	}
	if err := json.Unmarshal(raw, &manifest); err != nil {
		return nil
	}

	var dirs []string
	for _, section := range []map[string]string{
		manifest.Dependencies,
		manifest.DevDependencies,
		manifest.OptionalDependencies,
		manifest.PeerDependencies,
	} {
		for _, spec := range section {
			if !strings.HasPrefix(spec, "file:") {
				continue
			}
			rel := strings.TrimPrefix(spec, "file:")
			dirs = append(dirs, filepath.Clean(filepath.Join(dir, filepath.FromSlash(rel))))
		}
	}
	sort.Strings(dirs)
	return dirs
}

func buildResourceKeys(pkg discovery.Package, pathToPkg map[string]string) []string {
	return buildResourceKeysForOS(pkg, pathToPkg, runtime.GOOS)
}

// buildResourceKeysForOS is the testable version of buildResourceKeys that
// accepts an explicit OS name. This allows tests to verify Windows-specific
// lock key behaviour on non-Windows hosts.
func buildResourceKeysForOS(pkg discovery.Package, pathToPkg map[string]string, goos string) []string {
	keys := map[string]bool{
		pkg.Name: true,
	}

	for _, command := range pkg.BuildCommands {
		if goos == "windows" && isGradleCommand(command) {
			// Windows runners showed long-lived Java/Gradle processes when multiple
			// independent JVM packages were launched together. Serialize Gradle-backed
			// Java/Kotlin builds there the same way we already protect other shared
			// package-manager state such as Hex and LuaRocks.
			if pkg.Language == "java" || pkg.Language == "kotlin" {
				keys["global:gradle-windows-runner"] = true
			}
		}

		if pkg.Language == "elixir" && strings.Contains(command, "mix deps.get") {
			// Hex persists a shared cache under ~/.hex, which is not safe for
			// concurrent writes across packages in CI.
			keys["global:hex-cache"] = true
		}

		if strings.Contains(command, "rustup target add") {
			// rustup mutates the shared toolchain under RUSTUP_HOME.
			// Serialise target installs so concurrent wasm package builds do not
			// race while adding the same target.
			keys["global:rustup-targets"] = true
		}

		if luarocksTreeWriteRe.MatchString(command) {
			// LuaRocks uses a shared rocks tree under HOME on every platform.
			// Concurrent writes race for that tree lock and can leave packages
			// observing partially-installed local dependencies. Serialise
			// BUILDs that mutate the tree so sibling rock installs stay stable.
			keys["global:luarocks-tree"] = true
		} else if luaRocksTreeWriteViaScript(pkg.Language, pkg.Path, command) {
			// The same write, one script away: `sh tools/build.sh` whose
			// build.sh runs `luarocks make --local` (lua/microbenchmark).
			// See script_locks.go for how the script is found, why it must
			// stay inside the package, and when an unreadable one still
			// takes the lock.
			keys["global:luarocks-tree"] = true
		}

		if pkg.Language == "haskell" && strings.Contains(command, "cabal ") {
			// Cabal mutates the shared store under ~/.cabal and coordinates builds
			// through package database locks. Parallel package tests can contend on
			// those global resources, so serialize Cabal-backed Haskell BUILDs.
			keys["global:cabal-store"] = true
		}

		if pkg.Language == "ocaml" || opamCommandRe.MatchString(command) {
			// opam keeps ONE switch under ~/.opam, and OCaml BUILDs both
			// mutate it (`opam pin add`, `opam install --deps-only`) and read
			// it for the rest of the build (`opam exec -- dune runtest`). Two
			// at once can install over a switch another package is compiling
			// against. Every OCaml package takes the lock for its whole build,
			// so OCaml packages run one at a time while the rest of the shard
			// keeps every worker. This replaces CI's old `-jobs 1` whenever an
			// OCaml switch was active, which serialized ~1,000 unrelated
			// packages on every shard that happened to hold one OCaml package
			// and ran them past the 150-minute ceiling (#17631; OCAML05).
			keys[OpamSwitchLockKey] = true
		}

		if rubyGemInstallRe.MatchString(command) {
			// `bundle install` and `gem install` write into the one Ruby gem
			// home the runner's Ruby owns, and RubyGems takes no lock across
			// processes. Two packages that both need a gem nobody has
			// installed yet compile its native extension in the same
			// directory at once: main shard 11 (PR #17759) failed building
			// json-3.1.0 with mkmf's own temp log deleted from under it.
			// Same remedy as Hex and Cabal above.
			keys[RubyGemsLockKey] = true
		}

		if (pkg.Language == "csharp" || pkg.Language == "fsharp") && strings.Contains(command, "dotnet ") {
			// NuGet first-run migrations use global process mutex state outside
			// DOTNET_CLI_HOME. Parallel dotnet package builds can race there on CI.
			keys["global:dotnet-cli"] = true
		}

		for _, raw := range relPathRe.FindAllString(command, -1) {
			normalized := strings.ReplaceAll(raw, "\\", "/")
			abs := filepath.Clean(filepath.Join(pkg.Path, filepath.FromSlash(normalized)))
			if name, ok := pathToPkg[abs]; ok {
				keys[name] = true
			}
		}
	}

	result := make([]string, 0, len(keys))
	for key := range keys {
		result = append(result, key)
	}
	return result
}

// OpamSwitchLockKey is the resource lock every opam-touching build holds.
// code/scripts/ocaml_toolchain_lock.py pins this name: CI runs OCaml in
// parallel with other languages only because this lock exists.
const OpamSwitchLockKey = "global:opam-switch"

// RubyGemsLockKey is the resource lock every BUILD that installs Ruby gems
// into the shared gem home holds.
const RubyGemsLockKey = "global:ruby-gems"

// rubyGemInstallRe matches `bundle install` or `gem install` as commands
// (also `bundle exec gem install`), not as substrings of other words.
var rubyGemInstallRe = regexp.MustCompile(`(^|[\s;&|(])(bundle|gem)\s+install(\s|$)`)

// opamCommandRe matches `opam` as a command word, so a non-OCaml BUILD that
// drives opam (a scaffold fixture, say) is serialized with the OCaml ones,
// while a path or name merely containing "opam" is not.
var opamCommandRe = regexp.MustCompile(`(^|[\s;&|(])opam(\s|$)`)

// luarocksTreeWriteRe matches the LuaRocks subcommands that write the shared
// rocks tree: `make`, `remove`, and `install`. LuaRocks takes an exclusive
// lock on the tree for each of them, so two at once fail outright:
//
//	Error: command 'install' requires exclusive write access to
//	/home/runner/.luarocks - try --force-lock to overwrite the lock
//
// `install` was once missing here. `lua/tcp_client` runs
// `luarocks install luasocket --local`, ran unserialized beside another
// package's `luarocks make`, and failed a full-build shard with exactly that
// error. Read-only subcommands (`show`, `path`) do not take the lock and do
// not need serializing.
//
// A missed match costs a red shard while an extra one only serializes a
// build, so the pattern leans towards matching. The program name may follow
// any non-word character, which covers paths (`/usr/bin/luarocks`), quotes
// (`sh -c "luarocks make x"`), command substitution (`$(luarocks make)`) and
// shell operators. It may be `luarocks.bat` or `luarocks.exe`, and flags may
// precede the subcommand (`luarocks --local make`). `\b` ends the subcommand,
// so `make;`, `make)` and `make"` match while `makefile` does not.
var luarocksTreeWriteRe = regexp.MustCompile(`(^|[^A-Za-z0-9_.-])luarocks(\.bat|\.exe)?(\s+-{1,2}\S+)*\s+(make|remove|install)\b`)

func isGradleCommand(command string) bool {
	trimmed := strings.TrimSpace(command)
	if trimmed == "" {
		return false
	}

	for _, prefix := range []string{
		"gradle ",
		"gradle\t",
		"gradlew ",
		"gradlew\t",
		"gradlew.bat ",
		"gradlew.bat\t",
		"./gradlew ",
		"./gradlew\t",
		".\\gradlew ",
		".\\gradlew\t",
	} {
		if strings.HasPrefix(trimmed, prefix) {
			return true
		}
	}

	return trimmed == "gradle" ||
		trimmed == "gradlew" ||
		trimmed == "gradlew.bat" ||
		trimmed == "./gradlew" ||
		trimmed == ".\\gradlew"
}
