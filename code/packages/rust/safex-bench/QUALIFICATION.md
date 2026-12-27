# Evaluation harness qualification status

This component is an unpublished application and benchmark library extracted
from profiling warehouse `70a15ee6f5df19dbe957226b3e5f06f66bca3f3e` on the
separately qualified standard-builtins parent. Runtime packages are not copied
from the old integration branch. Historical result data remains on its pinned
published revision; new full-capture results are a separately owned child.

The complete default BUILD passes after the four-way diagnostic addition:
41 tests pass across the shell and smoke targets, with no ignored tests in
those targets. Default all-target Clippy with warnings denied and formatting
pass. The RE2-only release diagnostic builds and all 49 selected corpus cases
agree on complete capture output in four forward/reverse runs. This is H1
qualification only; it invokes no PCRE2 attack/backtracking campaign and is
not native Windows coverage.

The Cargo policy correctly fails for the new normal `regex-automata` name
and for normal `regex-syntax` use outside its language dev-only grant. The
repository owner's language approval does not cover this application. A
concrete manifest/kind-scoped exception proposal requires independent review
under B06 before release; this component grants no exception by inference.

Package capability analysis also fails: the inherited manifest's first fs
resource target is prose containing invalid characters. This is an unresolved
manifest/boundary qualification issue, not a passed scan. Do not turn it into
a broad grant merely to silence validation. Default and optional native/build
boundaries need honest scoped declarations and review.

The parent must merge, its final head and verified squash must be incorporated,
and all checks/reviews must bind the extracted component before opening a PR.
No Warehouse-Ready record is claimed by this qualification note.

The default BUILD is repeated after the one-case profiler boundary addition.
The same 41 tests pass, and all-target Clippy and formatting pass. Manual
8 KiB cases 5580, 21464 and 50273 agree on complete captures; a byte count over
1 MiB exits with usage status 2 before attempting to read a nonexistent file.
A separate generic-x86-64 release build with frame pointers provides a named
profiler boundary. The first artifact retained function symbols but stripped
DWARF; its function-level profiles remain valid. A corrected artifact with
explicit Cargo release debug/strip settings contains both .debug_info and
.debug_line, as verified from the emitted binary. Neither PCRE2 nor RE2 is linked
in that binary. These checks do not resolve the manifest/policy blockers above.
