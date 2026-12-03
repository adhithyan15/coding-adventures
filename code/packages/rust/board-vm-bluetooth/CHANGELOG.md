# Changelog

## Unreleased

- Bound queued CoreBluetooth notifications to 4,096 bytes per item, 4,096
  queued bytes, and 4,096 items per link. Notifications from an unselected
  peripheral or characteristic are ignored, and admission limits are checked
  before notification bytes are copied. Overflow becomes a terminal link
  error ahead of buffered data.
- Validate the bounded queue with Linux tests and an Apple-target compile check.
  Production line coverage is 80.35% on Linux; CoreBluetooth's 30 native lines
  are not executed there. The no-radio macOS selector test still needs actual
  macOS CI execution. These bounds apply to the Rust queue, not CoreBluetooth's
  operating-system buffers or physical radio behavior.
- Require `MacosCoreBluetoothRuntimeBleConnector` to be opened and used on the
  process main thread. Keep callback state alive through a counted `Rc`
  registration, use short checked borrows across run-loop dispatch, and send
  Objective-C `void` selectors with target-correct ABI signatures. A no-radio
  test binary exercises the registered selectors and nested link teardown on
  macOS; Linux and Apple-target cross-checks do not substitute for executing it
  on macOS. Miri is unavailable on the pinned Rust toolchain in this workspace.
- On the Linux production build, Tarpaulin 0.37.2 with its LLVM engine reported
  659/784 executable source lines covered (84.06%) across the Bluetooth package
  using all targets and no file exclusions. Tarpaulin does not implement branch
  coverage; macOS-only callback code is not compiled into this Linux denominator.
