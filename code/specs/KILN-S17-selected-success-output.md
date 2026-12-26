# KILN-S17: Selected Successful Package Output

**Status:** Implemented; hosted validation pending. Measurement only.

## Motivation and evidence

The Windows build job in PR #20466 (run `46329007079`, job `141568172730`, head `46e9572e9a7c5165bd48ed2429416c2b9148ed63`) processed a 6,140-package plan in 1,652 seconds; its affected-package step took 1,384 seconds. The final table contained 37 built rows and 6,103 skipped rows. The largest row was `go/programs/build-tool` at 916.4 seconds. `typescript/programs/engram-electron` took 72.8 seconds, despite being shown as the active package in a progress snapshot at 1,276.5 seconds.

The Go build-tool package runs two BUILD commands, in order:

```text
go build -o build-tool .
go test -timeout=15m ./... -v
```

The recipe is unchanged between the audited PR head and the current main baseline used for this proposal. The executor already captures each command's stdout and stderr in its `BuildResult`, but the report prints captured output only for failed packages. The successful Windows log therefore does not identify how much of the 916.4 seconds came from building versus testing. The package total must not be attributed to either command without further evidence.

## Proposed interface

Add an optional single-package selector:

```text
--show-success-output <qualified-package-name>
```

The CI build invocation may pass `--show-success-output go/programs/build-tool` to expose the already-captured output for that package. This option is diagnostic-only: it does not change package selection, command execution, concurrency, test inventory, environment, timeouts, cache behavior, or exit status.

After the ordinary build report, write both labeled stdout and stderr payload sections to the same writer used for the existing report (stdout). Emit them only when the exact selected package has status `built`. Preserve each captured payload byte-for-byte and untrimmed. Section headers and separator newlines must sit outside the payload bytes; do not add executor or per-stream I/O plumbing. Print the selected package's successful payload once. Failed package output continues through the existing failure-report path and must not be duplicated. Skipped, absent, unsupported, `would-build`, and dry-run results produce no successful-output sections. A selected package that is not built does not turn an otherwise successful build into a failure.

When `GITHUB_ACTIONS` is exactly `true`, bracket the selected sections with the runner's `::stop-commands::<token>` and `::<token>::` protocol so payload text cannot be interpreted as workflow commands. Generate a fresh opaque token from the operating system's cryptographic random source after package execution; never derive it from the payload, environment, path, or a fixed value. If token generation fails, suppress only the optional selected payload, print a plain-text notice, and preserve the build's original exit status. Outside GitHub Actions, print no guard lines.

With the option omitted, output must remain byte-for-byte identical to the existing behavior. Do not add command text, environment variables, configuration, or output from any unselected package. The selected successful output itself is shown verbatim: do not filter or redact its contents by matching test-output text. Keep the target fixed to one qualified package per invocation; do not add wildcard, multiple-target, or all-successful-package modes.

## Later change: every package-controlled block is guarded

Issue #22520: failed-package output was still printed raw. The same protocol now also brackets the report's package table and each failed package's section, one fresh token per block. The build tool's own annotations are written after the closing line. A token that occurs in the text it would enclose (ignoring case, as the runner does) is discarded and another drawn; if no safe token can be had, the block is replaced by a plain-text notice. This supersedes "Failed output continues through the existing failure-report path" only in that the path is now guarded.

The reporter no longer reads `GITHUB_ACTIONS` or the random source itself: the entry point injects both as `reporter.LogGuard`.

Issue #22687 extends the rule to the rest of the tool's text. A single value from a package, the repository, git or Starlark has CR and LF printed as `\r` and `\n` and has `::` and `##[` broken with a visible backslash. A multi-line diagnostic (validator errors, git's standard error) is bracketed by the same stop-commands protocol; with no safe token it is printed escaped on one line, not dropped. A Starlark VM panic is reported escaped and still exits 2. Removing problem matchers is deferred: it would outlast the build step, lose annotations for real errors, and depend on owner names that third-party actions control.

## Required checks

- Test the default reporter/CLI path for byte-identical output when the option is omitted.
- Test that a built selected package emits both captured streams once to the normal report writer, after the report, with labels that distinguish stdout from stderr and payload bytes unchanged.
- Test that GitHub Actions-looking payload lines stay inside one matching stop-commands guard, that ordinary terminal output has no guard, and that token-generation failure suppresses only the optional payload.
- Test that a failed selected package remains reported once through the current failure path, and that skipped or absent targets add no output.
- Test that the option does not change the build result or final exit status, including a build with an unrelated failed package.
- Confirm the Windows CI command passes only the exact Go build-tool package selector and retains its existing arguments, validation, language selection, and test commands.
- Run the relevant build-tool package tests and `go vet`; retain the existing test inventory.

## Scope and limits

This change exposes captured output to measure the contents and duration reports from the existing Go test suite. It does not add command-level timers, test-level instrumentation, output files, environment/config dumps, a general logging framework, a cache, or any build/test optimization. Hosted validation is needed to learn what the selected successful output contains; this measurement change makes no claim that it reduces the Windows critical path or brings required checks under ten minutes.
