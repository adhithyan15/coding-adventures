- `BrokerRoot::open_beneath(name, Read | Write)`. The kernel resolves the
  agent-supplied name beneath the root's descriptor, in one step:
  - on Linux, `openat2` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS |
    RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV`;
  - on macOS, `openat` with `O_NOFOLLOW_ANY`;
  - elsewhere, `Unsupported`.

  Names are checked before any system call: relative, no `.`, `..` or empty
  component, no NUL, at most 4 KiB. Only a regular file with exactly one
  link is returned. It is close-on-exec, opened non-blocking until `fstat`
  proves it regular, and never created or truncated. A caller replacing
  the contents calls `set_len` afterwards. The link count is defence in
  depth: the guarantee is that agents cannot link, and that the
  never-grantable directories are 0700.
