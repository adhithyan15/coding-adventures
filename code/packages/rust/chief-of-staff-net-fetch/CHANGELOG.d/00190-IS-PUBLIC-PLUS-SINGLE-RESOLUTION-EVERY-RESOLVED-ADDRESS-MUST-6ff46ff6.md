- `is_public` plus single resolution: every resolved address must be public,
  and the connection goes to the checked address. This closes DNS rebinding
  onto the daemon's own loopback API. IPv6 is an allowlist of global unicast
  `2000::/3`, minus Teredo, 6to4, ORCHID, benchmarking and documentation.
  NAT64 and every IPv4-embedding form are refused.
