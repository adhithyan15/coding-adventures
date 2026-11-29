---
category: Cross-platform & Windows BUILD_windows
---

# A Windows BUILD tool-availability guard and test must share one cmd line

The build tool runs each `BUILD_windows` line in its own `cmd /C` process. A
tool availability check on one line cannot control a test on the next line:
an `exit /b 0` skips only the remainder of that first process, then the test
line starts in a fresh shell. Put the availability check and test in one
conditional command, for example:

```bat
where tool >nul 2>nul & if errorlevel 1 (echo skipping & exit /b 0) else (tool test)
```

The explicit `exit /b 0` clears a prior nonzero error level in the absent-tool
branch; `echo` does not reliably do that. When the tool exists, the test
command's exit status becomes the build line's status.
