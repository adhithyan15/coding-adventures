- **Package verification refuses non-regular files before reading them**
  (issue 23971): `verify_agent_package`, `sign_agent_package` and
  `hash_package_contents` open each file, check the type on the opened handle
  and only then read it. Before, a FIFO in place of `PUBKEY_ID` or `SIGNATURE`
  blocked the read forever. On Unix the open uses `O_NONBLOCK` and
  `O_NOFOLLOW`. New error: `PackageVerificationError::NotRegularFile`. A FIFO,
  socket or device anywhere in a package is now refused (the walk used to skip
  it silently), as is a directory at a path the layout defines as a file. At
  most 65 bytes of `SIGNATURE` are read.
