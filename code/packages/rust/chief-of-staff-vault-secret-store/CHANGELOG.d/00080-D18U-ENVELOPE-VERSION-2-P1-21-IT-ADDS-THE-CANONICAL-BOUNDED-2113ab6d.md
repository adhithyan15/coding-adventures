- **D18U envelope version 2** (P1.21). It adds the canonical, bounded list of
  `host:port` destinations a secret may be sent to (U-E8: a DNS name and a
  port, never an IP literal, strictly ascending, at most 32). The encoder
  always writes version 2. Version 1 records still decode, with no
  destinations (U-E9), so a secret provisioned before this change is not usable
  with `net.fetch` until it is re-`put`. Absent never means anywhere.
