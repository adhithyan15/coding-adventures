# KILN-S17: Selected Successful Package Output

**Status:** Proposed, measurement only. No runtime change is authorized until this specification is reviewed.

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

After the ordinary build report, print labeled stdout and stderr payload sections only when the exact selected package has status `built`. Preserve the captured payload bytes and identify the package and stream in each section. Print the selected package's successful payload once. Failed package output continues through the existing failure-report path and must not be duplicated. Skipped, absent, unsupported, and dry-run results produce no successful-output sections. A selected package that is not built does not turn an otherwise successful build into a failure.

With the option omitted, output must remain byte-for-byte identical to the existing behavior. Do not print command text, environment variables, configuration, or output from any unselected package. Keep the target fixed to one qualified package per invocation; do not add wildcard, multiple-target, or all-successful-package modes.

## Required checks

- Test the default reporter/CLI path for byte-identical output when the option is omitted.
- Test that a built selected package emits both captured streams once, after the normal report, with labels that distinguish stdout from stderr.
- Test that a failed selected package remains reported once through the current failure path, and that skipped or absent targets add no output.
- Test that the option does not change the build result or final exit status, including a build with an unrelated failed package.
- Confirm the Windows CI command passes only the exact Go build-tool package selector and retains its existing arguments, validation, language selection, and test commands.
- Run the relevant build-tool package tests and `go vet`; retain the existing test inventory.

## Scope and limits

This change exposes captured output to measure the contents and duration reports from the existing Go test suite. It does not add command-level timers, test-level instrumentation, output files, environment/config dumps, a general logging framework, a cache, or any build/test optimization. Hosted validation is needed to learn what the selected successful output contains; this measurement change makes no claim that it reduces the Windows critical path or brings required checks under ten minutes.
