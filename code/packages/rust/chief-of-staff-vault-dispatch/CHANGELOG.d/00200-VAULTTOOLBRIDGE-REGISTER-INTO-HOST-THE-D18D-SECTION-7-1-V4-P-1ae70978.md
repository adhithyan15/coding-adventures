- `VaultToolBridge::register_into_host` — the D18D section 7.1 V4 path, which
  registers through the host runtime's checked `register_handler` so the
  tool-allowed, `Tier2` ceiling, and `vault:lease` / `vault:direct` capability
  checks all apply. Registration failures are returned, not swallowed.
