- **The end-to-end tests run their channels through a real broker** (D18S
  P2.6d-2c). The weather reference agent and the production Level 1
  composition now configure `[hosts.broker]`. They compose the brokers with
  the daemon's own `compose_channel_brokers` and assert that one ran for
  the agent. The broker is `chief-of-staff-host-test-broker`, a test
  fixture built in this crate whose body is the production broker's,
  behind the new `test-broker` feature (BUILD enables it), so a release
  build or `cargo install` of the host does not produce it. Off
  Linux, where no verified broker launch exists yet, both tests show the
  composition refusing instead.
