## Unreleased — 2026-12-26 JVM stderr notices

### Fixed

- The `lang_matrix` JVM column no longer fails when the host sets
  `JAVA_TOOL_OPTIONS`, `_JAVA_OPTIONS` or `JDK_JAVA_OPTIONS` (#22992). The JVM
  announces each on stderr before the program runs, and the harness parsed that
  banner as the entry result. A shared test helper
  (`tests/common/jvm_notice.rs`) strips only the leading notice lines; the
  variables stay set for the child, and program output is never dropped.
  `op_conformance`'s trap-kind search uses the same helper.
