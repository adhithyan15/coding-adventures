# SC01 slice 1: allowlist and deny-default Seatbelt profile

Add `policy` (capability manifest to resolved allowlist with canonical paths;
unenforceable capabilities rejected) and `profile` (allowlist to a
`(deny default (with message "<run tag>"))` Seatbelt profile). Tests cover
quote, parenthesis, backslash and control-character injection in paths.
