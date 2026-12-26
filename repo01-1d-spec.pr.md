## Summary

VER31f is the mechanism for VER31d §4.3, which you approved: a published package ships with its first-party dependencies inlined and declares none. It meets REPO01 step 1d's ten requirements, each mapped to a section.

It covers:
- **F8 on the tree:** no third-party runtime dependencies; first-party ones only as `file:` source dependencies listed in `first-party-names.json`.
- **The pack step:** copy each closure member's runtime files to `inlined/<dir>/`, rewrite imports to relative paths, and record every file's SHA-256 in `inlined.json`.
- **New gate checks:**
  - F8b (amended): the shipped `package.json` is generated from a key allowlist; it has no scripts, `imports` or dependencies;
  - F8c: the whole artifact rebuilds byte-identically, in a new, separate `rebuild` job;
  - F8d: `inlined.json` is canonical and byte-compared;
  - F8e: every module specifier resolves inside the artifact, and dynamic resolution is refused;
  - F8f: a raw-bytes scan finds no first-party name;
  - F8g: an observed install against canary packages;
  - each inlined member meets the floor itself, F8 included;
  - after publish, the registry document must match the tarball.
- The VER31a §2.4 disclosure and `inlined_by.py`, which lists what must be re-released after a fix.

Specification only. Three open questions for the owner (§13).

r2 follows a first security review that did not pass (6 HIGH, 8 MEDIUM). Containment now rests on three independent checks:
- an allowlist of what any shipped file may resolve, checked with a real parser;
- a whole-artifact reproducible rebuild, in a separate job;
- an observed install against canary packages.

Stacked on the VER31d spec PR.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AFQKxb1oUEULoQcWY6Ee4b
