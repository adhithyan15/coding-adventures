# Changelog

All notable changes to this project will be documented in this file.

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD` and `BUILD_windows` to build `@coding-adventures/test-bootstrap` and `@coding-adventures/multi-directed-graph` before running `npm run build` and `npm test`, and added `.gitignore`.

### Added

- Added `createFeedForwardNetwork()` for authoring matrix-shaped feed-forward
  networks from input names, layer weights, biases, activations, and output names.
- Added a `constant` primitive for scalar bias or literal nodes.
- Added `createXorNetwork()` as an explicit hidden-layer graph example.

## [0.1.0] - 2026-04-29

### Added

- Added a generic `NeuralNetwork` model backed by `MultiDirectedGraph<string>`.
- Added primitive helpers for inputs, weighted sums, activations, and outputs.
- Added reserved `nn.*` metadata authoring helpers for VM compiler consumption.
