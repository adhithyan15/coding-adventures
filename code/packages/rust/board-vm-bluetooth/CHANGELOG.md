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
