---
category: CI & GitHub Actions
---

# When a merge adds a dependency to BUILD, add it to BUILD_windows too

**What went wrong.** Vitest exit wave 38 (#21776) gave `symbolic-vm` its own
BUILD file, which made `cas-factor` a known transitive local dependency of
`spreadsheet-engine`. While resolving a merge conflict with main, `cas-factor`
was added to `spreadsheet-engine/BUILD` but not to `BUILD_windows`. Linux and
macOS passed; the Windows build failed validation with
`missing prerequisite refs for standalone builds: typescript/cas-factor`.

**Why local validation missed it.** The build tool's discovery picks the
platform BUILD file with `runtime.GOOS`, so
`build-tool -validate-build-files` on Linux only checks `BUILD`, never
`BUILD_windows`. A clean local run says nothing about the Windows file.

**What to do.** Whenever a package has both `BUILD` and `BUILD_windows`, change
them together. Before pushing, diff the `../<pkg>` references of the two files
for every changed package; they should name the same sibling packages:

```sh
for dir in $(git diff --name-only origin/main...HEAD | grep -E '/BUILD(_windows)?$' | xargs -n1 dirname | sort -u); do
  [ -f "$dir/BUILD_windows" ] || continue
  comm -3 <(grep -oE '\.\./[a-z0-9-]+' "$dir/BUILD" | sort -u) \
          <(grep -oE '\.\./[a-z0-9-]+' "$dir/BUILD_windows" | sort -u) \
    | sed "s|^|$dir: |"
done
```
