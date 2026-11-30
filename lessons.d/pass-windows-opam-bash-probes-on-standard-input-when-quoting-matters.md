---
category: Cross-platform & Windows BUILD_windows
---

# Pass Windows opam Bash probes on standard input when quoting matters

On a Windows CI runner, the reviewed OCaml bootstrap resolved the expected
MinGW compiler and archiver and passed the target-machine and archiver-version
checks, then failed at `trap "rm -rf \"$tmpdir\"" EXIT` with
`trap: usage: trap [-lp] [[arg] signal_spec ...]`. The job did not reach the
Warrant tests. The log located the failure at the quote-sensitive trap, but did
not prove which Windows argument conversion changed the command text.

Keep the probe in a quoted heredoc and invoke `opam exec -- bash -s` so the
probe source travels over standard input rather than as a shell-source argument
through native Windows process argument handling. Keep the cleanup trap
single-quoted (`trap 'rm -rf -- "$tmpdir"' EXIT`) so `$tmpdir` is expanded when
the trap runs, including when the temporary directory path contains spaces.
Exercise the extracted workflow invocation with an `opam` argv shim and fake
compiler/archive commands on a non-Windows host, including success, failure,
and cleanup; that checks the shell contract but does not replace the Windows CI
run that validates native opam and process argument behavior.
