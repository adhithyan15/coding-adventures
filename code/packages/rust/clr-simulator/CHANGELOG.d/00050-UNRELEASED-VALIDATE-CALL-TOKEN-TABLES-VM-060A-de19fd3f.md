## Unreleased — validate call token tables (VM-060a)

Reject non-MethodDef call tokens before consuming arguments or changing frames.
MemberRef and other table rows no longer alias internal methods by ordinal.
Tests cover valid call/return, unsupported tables with unchanged state, and
invalid MethodDef ordinals. Host callbacks remain unsupported.

