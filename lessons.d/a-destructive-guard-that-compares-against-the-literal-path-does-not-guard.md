---
category: Cross-platform & Windows BUILD_windows
---

# A destructive guard that compares against the literal path "/" does not guard the Windows drive root

`unix-tools`' `rm --preserve-root` refused only when `os.path.abspath(path) == "/"`.
On Windows `abspath("/")` is the current drive root (`D:\`), so the guard never
fired. Its own test, `test_preserve_root`, calls `remove_file("/", recursive=True)`,
and on a Windows CI runner that meant `shutil.rmtree("D:\")`: the checkout was
deleted *while the build was still running*. The `.cargo/config.toml` at the
repository root went first, which surfaced as unrelated `go/programs/build-tool`
tests (`TestFixedPoint*`, `TestGameClock*`) failing with "cannot find the file
specified" on every Python PR that happened to build `unix-tools` on Windows.

It took about a day to find because the symptom was far from the cause: the
failing tests were in a different language and only ran *after* the culprit, and
Windows builds that did not build `unix-tools` stayed green. What located it was a
diagnostic step that polled for the file and logged the process list when it
vanished, which pointed at the `unix-tools` package; reading its `rm` tests then showed `test_preserve_root`.

### What to do differently

- Never test or implement a "refuse to delete the root" guard by comparing against
  a literal `"/"`. A root is the directory that is its own parent
  (`os.path.dirname(p) == p`), which is true for `/` and for `D:\` alike. Resolve
  symlinks as well.
- A test that drives a destructive code path with a dangerous argument (`/`, `~`,
  `.`) is only safe if the guard is verified on every OS in CI; treat it as
  suspect until it has passed on Windows, and prefer asserting on the guard's
  pure predicate over executing the destructive call.
- When an unrelated file in the checkout "disappears" mid-build on one OS, suspect
  a test that deletes, and bisect by timestamp: log the file's disappearance with
  the running processes and the build tool's per-package progress lines.
