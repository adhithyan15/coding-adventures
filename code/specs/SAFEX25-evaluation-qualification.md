# SafeX evaluation harness extraction and qualification

This unit adds only the unpublished safex-bench evaluation program, its tools,
fixtures and profiling diagnostics on the separately
qualified safex-std/language/regex/VM stack. Do not restore runtime sources
from the original integration branch. Existing matching APIs and budgets stay
unchanged. The owner's current direction has no fixed performance target.

Source is selected from the profiling warehouse at
70a15ee6f5df19dbe957226b3e5f06f66bca3f3e. Historical result archives remain
preserved on that published source revision, separate from this implementation
slice; link them explicitly rather than copying them into the initial PR.
New measured evidence is a separately owned child slice. Historical results remain historical;
new descriptive reports and capture/cache diagnostics are independent of them.
Fresh measurements record exact source and immutable binary identity. Full
capture output must agree before comparison; cache reuse is reported rather
than silently treated as equivalent to fresh per-call workspace allocation.

Before release, run the extracted package BUILD, formatting, all-target
Clippy, dependency policy and capability analysis. Resolve invalid capability
metadata and undeclared application/build/FFI boundaries instead of granting
broad authority solely to silence a check. Record any remaining analysis or
native-platform coverage limitations. Default qualification invokes no PCRE2
attack/backtracking campaign. Native engine qualification is separate.

The normal dependencies regex-automata and regex-syntax require separately
reviewed, manifest/kind-scoped entries for this publish=false program under
B06. The owner's safex-lang dev-only approval does not cover these entries.
Prepare the exact tested/reviewed proposal before requesting owner review;
no Ready marker or PR until the grants and parent merge are satisfied.
