---
category: Cross-platform & Windows BUILD_windows
---

# A test that chmods a file executable must check what the host file system kept

**What went wrong.** `TestLuaRocksLockWordSweepCatchesUnknownForms` (go build-tool, #22518) wrote an extension-less fixture `tools/runner`, called `os.Chmod(..., 0o755)` and expected the Lua word sweep to treat the file as script-like through its executable bit. The test passed on Linux and failed on the Windows CI runner. On Windows, `os.Chmod` only toggles the read-only attribute, and `os.Stat` always reports `0666`/`0444`, so the file never had an executable bit to find.

**The fix.** After the chmod, the test stats the file and checks the claim that matches what the host kept:
- **The bit survived:** the sweep must take the lock.
- **The bit did not survive:** the sweep must not take the lock. Windows runs nothing without a PATHEXT extension, so not locking is the correct behaviour there too.

Both branches assert something, and nothing is skipped.

**Do differently.** Any test that relies on POSIX permission bits (exec, setuid, group/other bits) must either:
- run under `//go:build unix`, `#[cfg(unix)]` or the language's equivalent, with a cross-platform sibling for the Windows behaviour; or
- stat the file after setting the bits and assert against what the host actually stored.

Check a Linux-only test run against the Windows leg before calling such a test portable.
