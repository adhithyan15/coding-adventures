---
category: BUILD files & dependency management
---

# A BUILD line runs on every CI platform, so it must not require a column only some hosts can run

**What went wrong.** `lang-aot/BUILD` ran the nib-conformance test with `NIB_CONFORMANCE_REQUIRE_TOOLS=native,...`. `lang-aot` has no BUILD_windows, so the Windows job runs the same line, and the `native` column cannot run on a Windows host at all. The harness reported all 404 native cells as not run and failed the build. It had not shown up earlier because a separate BUILD-validator failure (see the empty-inline-env lesson) stopped `detect` before Windows ever reached the test. Fixing one failure exposed the next, a 55-minute Windows round trip later.

**Fix.** Drop `native` from the BUILD list. The harness already requires `native` itself, but only on Linux and macOS (`parse_required`). A requirement that only makes sense on some hosts belongs in code that knows the host, not in a BUILD line that every platform runs.

**Do differently.**
- Before adding a "must not skip" requirement to a BUILD line, ask whether every CI platform (Linux, macOS, Windows) can satisfy it.
- When you fix a CI failure that stopped a job early, also check what the job would have run next on each platform.
