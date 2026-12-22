- **`refusing_unbrokered_channels()`** (D18S P2.6d-2c). With it set, a host
  whose launch bindings name any channel fails to launch, with the new
  `ChannelsNeedBroker`, unless channel brokers are configured, so it never
  runs only to fail each channel request. The orchestrator always sets it;
  this crate's own tests, which answer channel requests through the manual
  adapter API, do not.
