---
category: Native extensions & FFI
---

# A native library copied into a generated project folder is not in the build output

The Venture WinUI launch test copied `venture_browser_windows.dll` into the
generated project folder. The emitted `.csproj` once copied every `*.dll` from
there to `$(OutDir)`. #12026 rightly narrowed that to `mosaic_app.dll`, and the
other consumers of the glob were not updated: the launch test and
`build-all.ps1`. The app then failed at its first P/Invoke with
`DllNotFoundException`, and reported only a 30 second timeout.

It stayed hidden because `ci.yml`'s Venture Windows step sets
`MOSAIC_SKIP_INTERACTIVE_WINDOWS_ACCEPTANCE=1`, so it builds without launching.
Only the general Windows BUILD step launches, and only when a diff reaches the
package.

- Copy a native library beside the built executable, not beside the project.
- When narrowing a glob, search for every place that relied on the old width.
- A load failure should record the file name and whether it exists beside the
  executable.
