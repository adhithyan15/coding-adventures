---
category: TypeScript / JavaScript
---

# npm exec --offline and npx run cached or PATH tools that the lockfile does not install, so call node_modules entry files with node

**What went wrong.** The TypeScript test step was
`npm exec --offline -- vitest run --coverage`. `--offline` only stops
downloads: when the project does not install `vitest`, npm runs whatever copy
is in the machine's npm/npx cache, and `--no` does not prevent that once it is
cached. Plain `npx` can also download one (#24135).

**The fix.** Run the file the lockfile installed, by its path:
`node node_modules/vitest/vitest.mjs run --coverage`. Node does not search
anywhere else for a relative script path, so a missing runner fails.

**Do differently.** A command that must use only what a lockfile installs
should name the installed file. Take the file from the package's `bin`, and
test the failing case with a decoy on `PATH` and in a parent `node_modules`.
