- `BrokerRoot::open(root, never_grantable)`, D18S S-K5's start-time proof
  (#13980 P2.6c). It canonicalizes the root and each never-grantable path,
  and refuses the root when either contains the other. A never-grantable
  path that does not exist yet is compared through its nearest existing
  ancestor. A relative path is made absolute first. A path with `..` in its
  missing tail cannot be compared exactly, so it is refused as an overlap:
  the proof fails closed. The same goes for an ancestor that exists but
  cannot be resolved (`EACCES`, `ELOOP`, `ENOTDIR`); only `ENOENT` counts as
  missing. After the open, the descriptor's own path (`/proc/self/fd`,
  `F_GETPATH`) must equal the path that was proved; otherwise the result is
  `RootMoved`, or `RootUnverifiable` when the kernel cannot report it. On macOS, `O_NOFOLLOW_ANY` is proved honored first, or the
  result is `Unsupported`.
