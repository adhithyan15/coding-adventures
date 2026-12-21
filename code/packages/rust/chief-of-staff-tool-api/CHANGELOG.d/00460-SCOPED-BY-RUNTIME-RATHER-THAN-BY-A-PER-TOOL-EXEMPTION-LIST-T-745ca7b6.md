- Scoped by RUNTIME rather than by a per-tool exemption list. The exemption is
  a property of who is looking, not of the tool: the smart-home audit and
  access-review readers exist to report on principals and must keep doing so,
  and they simply cannot be registered into an agent surface because
  `check_registration` refuses a tool that names a peer in its schema. A
  per-tool list would have to be maintained forever and would drift.

