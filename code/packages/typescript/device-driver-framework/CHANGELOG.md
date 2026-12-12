# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, `BUILD_windows`, `README.md`, and `package-lock.json` to install and build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## [0.1.0] - 2026-03-21

### Added
- `DeviceType` enum with CHARACTER, BLOCK, and NETWORK values
- `CharacterDevice`, `BlockDevice`, and `NetworkDevice` interfaces
- `DeviceRegistry` for registering and looking up devices by name or major/minor
- `SimulatedDisk` block device with configurable size and 512-byte blocks
- `SimulatedKeyboard` character device with FIFO buffer and interrupt 33
- `SimulatedDisplay` character device with 80x25 framebuffer and cursor tracking
- `SimulatedNIC` network device with packet queues and SharedWire broadcast
- `SharedWire` for connecting multiple NICs on a simulated network
- Type guard helpers: `isCharacterDevice`, `isBlockDevice`, `isNetworkDevice`
- Comprehensive test suite covering all device types, registry, and integration
