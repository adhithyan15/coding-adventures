- **Breaking**: `register_secret` now takes a `SecretPolicy`, and
  `request_lease` takes a `VaultLeaseRequest` carrying the requesting agent.
  Implements VLT06's per-secret admission policy: each secret declares
  `allowed_agents` and `allowed_mode`, and both request paths apply them before
  the payload leaves storage. Previously any caller that cleared the D18D tool
  gate — which is per-tool and runs once at registration — could name any
  registered secret in either mode, including leasing one configured for direct
  delivery only, which hands over exactly the material direct mode withholds.
