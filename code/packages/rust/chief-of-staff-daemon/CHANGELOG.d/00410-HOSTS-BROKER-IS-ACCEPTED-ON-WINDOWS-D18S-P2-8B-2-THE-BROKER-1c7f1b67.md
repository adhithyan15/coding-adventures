- `[hosts.broker]` is accepted on Windows (D18S P2.8b-2). The broker is
  verified at startup as on Linux (`BrokerExecutable` on a mismatch) and
  launched by the launcher through the AppContainer applier.
  `the_broker_binary_is_verified_at_startup` runs on Windows too, with its
  TOML paths escaped. `BrokerUnsupported` remains for platforms with no
  applier.

