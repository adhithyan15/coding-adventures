---
category: Supply chain & CI pinning
---

# javac -version may write to stdout or stderr

**What went wrong.** A fixed-JDK eligibility check read only `javac -version`
stderr. The installed Eclipse Temurin 21 compiler reports the successful version
string on stdout, so the otherwise matching `JAVA_HOME` and `PATH` were rejected
and the cache silently used the direct compiler path.

**The fix.** Check the command's exit status and search both stdout and stderr
for the expected version prefix. Keep the profile smoke test asserting the
optimized path actually ran; a passing test with fallback enabled does not
validate cache behavior.

**Do differently.** Do not infer which output stream a JDK utility uses from a
different distribution or release. Validate the stream behavior of the pinned
toolchain and count the compiler invocations in the fast-path smoke test.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
