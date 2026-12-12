# S6b runs the v2 binding conformance cases

Added a pure, bounded Warrant v2 binding parser and validator using the existing
VER04r grammar, closed reason set and shared 176-case fixture. The v2 kit now
executes those cases and accounts them as run instead of skipping the category.

This closes only the binding-vector portion of S6b. Runtime import and source
containment, session and manifest handling, the four runner-side negative and
alias fixtures, and the Python v2 corpus-reader follow-ups remain separate work.
