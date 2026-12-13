---
category: CI & GitHub Actions
---

# Windows runner images can drop unzip from Git Bash; extract zips with PowerShell Expand-Archive

**What went wrong.** On 2026-12-11 every Rust PR's `build (windows-2025)` job
started failing at "Install qpdf for the PDF oracle tests" with
`unzip: command not found` (exit 127). Nothing in the repo had changed; the
runner image had moved to `windows-2025-vs2026` 20261207.335.1, which no longer
puts `unzip` on the Git Bash PATH. Earlier runs of the same PR head had passed
that step.

**Fix.** Extract with the Windows PowerShell built-in, passing native paths:

```bash
powershell -NoProfile -NonInteractive -Command \
  "\$ErrorActionPreference = 'Stop'; Expand-Archive -LiteralPath '$(cygpath -w "$zip")' -DestinationPath '$(cygpath -w "$dir")' -Force"
```

`$ErrorActionPreference = 'Stop'` makes a failed extraction exit nonzero so the
`bash -eo pipefail` step fails; `-LiteralPath` avoids wildcard expansion.

When a pinned third-party action calls `unzip` internally, keep the action pin
and adapt only the observed command through a Windows-only temporary `PATH`
shim. Pass native paths through environment variables rather than interpolating
them into PowerShell source, reject unsupported arguments, and smoke-test the
shim even when the action may use a cached download.

**Do differently.** In a Windows `shell: bash` step, rely only on tools that
ship with Windows itself (PowerShell, `tar.exe` in System32) or that the step
installs. Git-for-Windows extras such as `unzip` are image contents, not a
contract. When a Windows step fails with exit 127 and the repo did not change,
compare the "Runner Image" version in the job's "Set up job" log with the last
green run before debugging the script.
