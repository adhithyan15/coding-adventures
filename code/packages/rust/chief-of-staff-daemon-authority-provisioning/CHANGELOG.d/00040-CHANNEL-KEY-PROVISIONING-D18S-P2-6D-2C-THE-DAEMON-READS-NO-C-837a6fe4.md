- Channel-key provisioning (D18S P2.6d-2c). The daemon reads no channel key
  file: `[data_plane] channel_keys` belongs to the per-agent brokers, and the
  broker launcher opens one agent's key files when it launches that agent's
  broker. Gone with it: `ProvisionedAuthorities::channel_keys`, `into_parts`,
  and the `InvalidHome`, `InvalidIdentity`, `SecretFile` and `ChannelKey`
  errors.

### Changed

