- **Breaking:** `ChannelBrokers::new` takes an `Arc<BrokerProgram>` (D18S
  P2.7b). That is the broker, plus the Seatbelt shim on macOS, in place of
  the broker's `Arc<VerifiedExecutable>` alone.
