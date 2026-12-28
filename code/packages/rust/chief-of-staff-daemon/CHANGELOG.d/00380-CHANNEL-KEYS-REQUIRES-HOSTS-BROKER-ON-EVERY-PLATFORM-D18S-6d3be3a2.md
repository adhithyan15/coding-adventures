- **`channel_keys` requires `[hosts.broker]`, on every platform** (D18S
  P2.6d-2c, the owner's decision; #13980). The daemon refuses to start
  with `ChannelKeysNeedBroker` otherwise. Off Linux `[hosts.broker]` is
  itself refused, so `channel_keys` cannot be configured there until the
  macOS and Windows broker steps.
  - The daemon reads no channel key file itself: its data plane provisions
    only the model providers.
  - `compose_channel_brokers` is public, so an end-to-end test composes the
    brokers exactly as the daemon does.
  - `compose_host_data_plane` and `compose_host_data_plane_with_fetcher`
    no longer take a clock: nothing they build needs one now.
