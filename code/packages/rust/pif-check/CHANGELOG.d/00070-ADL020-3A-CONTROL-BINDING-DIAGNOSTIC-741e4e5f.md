### ADL-020.3a: strict control-binding diagnostic

- Added an opt-in diagnostic that hashes raw controls and reuses the actual chain loader and goal checker.
- The output is explicitly diagnostic-only; rules-v2 bytes are identified but not parsed or executed, and no signer authentication or ADL eligibility is claimed.
- Legacy sign-off parsing and CLI behavior remain unchanged; unbound registry/withdrawal controls are refused in strict mode.
