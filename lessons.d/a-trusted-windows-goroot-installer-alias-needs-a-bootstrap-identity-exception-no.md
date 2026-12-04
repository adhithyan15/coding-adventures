---
category: Cross-platform & Windows BUILD_windows
---

# A trusted Windows GOROOT installer alias needs a bootstrap identity exception, not a weaker caller path check

The hosted Windows job selected Go 1.26.1 through `actions/setup-go`. The setup step created `C:\\hostedtoolcache\\windows\\go\\1.26.1\\x64` as a link to the installation on `D:`; `go env` reported the C: alias as GOROOT, and the selected `go.exe` was reached through that same alias. The producer's no-reparse path policy correctly refused it, so every positive producer case failed before analysis.

Do not make the ordinary producer path checker follow links or accept arbitrary aliases. A future fix should have the trusted Windows package bootstrap identify the installed toolchain's physical root before invoking Go, verify that the setup-selected executable and physical `bin\\go.exe` are the same file with the expected digest/version, and use that one physical root consistently for the child Go process, `GOROOT`, source containment, and tool digests. Keep reparse rejection for caller-provided source/output paths and for nested toolchain paths.

Two ambient-context tests also hard-coded `windows` as the conflicting `GOOS`. On Windows that is the active context, so the test correctly accepts it. A negative must choose a value different from the host context; keep a separate same-host positive. The CI evidence is retained with PR 20918 job 144878765315 and run 47256301124.
