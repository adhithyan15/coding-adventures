---
category: CI & GitHub Actions
---

# A site built in one Node process needs an explicit heap limit once it nears V8's default

PR #21530 (products design pass B) failed only on `build (macos-latest)` with
"Reached heap limit ... JavaScript heap out of memory" in `forme build`. The
diff looked like the cause, but measurement showed it was not a regression.
Peak RSS of a clean build was 2.49 GB before the change and 2.57 GB after
(+85 MB). The build was already above V8's default old-space limit of about
2 GiB on the macOS runner. Linux runners have more memory, so they passed. Any
small change could have tipped it over.

The fix was to make the limit explicit in the site's build script:
`node --max-old-space-size=4096 node_modules/@coding-adventures/forme-cli/bin/forme.mjs build`.
Call `node` directly, because an inline `NODE_OPTIONS=...` prefix does not work
in Windows shells.

What to do differently:

- On a heap OOM, first measure peak memory before and after the change (sample
  `VmHWM` from `/proc/<pid>/status`). Reproduce with
  `NODE_OPTIONS=--max-old-space-size=2048` to mimic the smaller runner.
- If the delta is small, the real problem is missing headroom. Set the limit
  explicitly rather than trimming the change.
- Search for every place that starts the same build, not only the npm script.
  Tests that run `execFile(process.execPath, [forme.mjs, ...])` need the flag
  too. Here the reproducible-build test ran out of heap on the next macOS run.
- `--trace-gc` is rejected in `NODE_OPTIONS` (exit 9); pass it as a `node` flag.
