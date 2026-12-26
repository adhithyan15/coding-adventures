### Changed: every number is now PRV00 section 20's

- Errors, capability, warning and check bits, phase, stage, confidence, network
  and scan states, code class and transport are typed; reserved ones are
  `Malformed`.
- `reply` is one `Reply` enum with the type bytes `0x30` to `0x33` and `0x3F`,
  in place of the body-only functions. `ScanPage` and its entries are new.
- `Status` requires seven fields that agree with its phase.
- `Refuse` carries an allow-list of codes, and seconds (1 to 3600) with
  `RateLimited` only. `Error` never carries the handshake's three codes.
- Version and suite lists must ascend and never hold 0.
- Empty fragments are dropped.
