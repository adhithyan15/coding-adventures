- `NetAllowlist` authorizes against the calling host's signed `net:dns` and
  `net:connect` capabilities through `operation-primitives`' exact-match
  allowlist:
  - It refuses IP-literal hosts.
  - It treats a malformed signed target as an error, not a skip.
  - It yields `None` for a host with no network capability, which is then not
    offered the tool.
