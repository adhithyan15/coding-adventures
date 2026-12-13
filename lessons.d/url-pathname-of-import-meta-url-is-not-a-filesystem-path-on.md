---
category: Cross-platform & Windows BUILD_windows
---

# URL.pathname of import.meta.url is not a filesystem path on Windows; use fileURLToPath

`code/sites/products/now-building-size.test.ts` located the repository with
`new URL(".", import.meta.url).pathname`. On Linux that is `/home/.../products/`,
so the test passed locally. On Windows the URL is `file:///D:/a/...`, its
pathname is `/D:/a/...`, and `path.resolve` treats that as a root-relative path
on the current drive: Node opened `D:\D:\a\...\portfolio-stats.json` and the
`build (windows-2025)` job failed with ENOENT.

The sibling tests already used `fileURLToPath(new URL(".", import.meta.url))`,
which returns `D:\a\...` on Windows. That (or `import.meta.dirname` on Node
>= 20.11) is the fix.

### What to do differently

- Never pass `URL.pathname` to a filesystem API; convert with `fileURLToPath`.
- When a new test reads files, copy the path setup from a sibling test that
  already runs on Windows instead of writing a new one.
- A Linux-only local run cannot catch this. Check it cheaply with Node's
  `path.win32` and `fileURLToPath(url, { windows: true })`.
