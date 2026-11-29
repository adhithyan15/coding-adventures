The `lang_matrix` JVM test harness now reuses the immutable class files for its
two constant Java host helpers within one test process when the declared
Temurin 21 profile is active. Each case still receives private helper files
and starts a fresh JVM. Environments with custom Java options or classpaths
continue to use direct per-case compilation.
