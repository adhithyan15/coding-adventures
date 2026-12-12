## Unreleased - 2026-11-29 - `lang_matrix` JVM helper class reuse

The `lang_matrix` JVM test harness now reuses the immutable class files for its
two constant Java host helpers within one test process when the declared
Temurin 21 profile is active. Each case still receives private helper files
and starts a fresh JVM. Environments with custom Java options or classpaths
continue to use direct per-case compilation.

In the recorded Linux Temurin 21 run, the same 76 exact matrix tests reported
368.04 seconds with reuse versus 801.44 seconds before it (54.08% less test
time). This comparison covers that filtered group only; it is not a full
package or CI wall-time result.
