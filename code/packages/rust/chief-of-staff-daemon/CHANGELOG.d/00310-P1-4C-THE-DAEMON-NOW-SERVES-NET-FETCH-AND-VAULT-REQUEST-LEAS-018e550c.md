- **P1.4c: the daemon now serves `net.fetch` and `vault.request_lease`** (D18V
  "Daemon composition"). They come from a second model-tool source,
  `agent_tools::AgentModelTools`, composed beside smart home. Unlike smart
  home, it gives each host a different surface:
  - **Surface (V-D2).** It is derived from the host's own package, which is
    verified against the daemon keyring and pinned to the registration's
    `package_hash`. The manifest's tier may not exceed the signing key's
    ceiling. Every tool goes through the host runtime's `check_registration`
    (allowed tools, tier, tool capabilities). `net.fetch` also needs a
    `net:connect` capability. `vault.request_lease` also needs a vault and a
    `vault_access` mode of `leased` or `both`. Surfaces are cached under host
    name, package path and package hash, so editing a package after it is
    registered cannot widen it.
  - **Identity (V-D3).** Every call runs as the registration's host name.
  - **Leases (V-D4).** The manifest's `vault_access` narrows a lease request
    (which secrets, and the longest TTL) before the vault's own policy sees
    it.
  - **Credentials (V-D5).** They are redeemed through `consume_for`, so a lease
    is bound to the host it was issued to and the secret to its provisioned
    destinations. Every refusal reads `credential_refused`.
  - **Errors (V-D6).** Failures are tool results carrying
    `details.reason`, not transport failures.
