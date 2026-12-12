# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Ported tests off xUnit onto `csharp/test-bootstrap` (`CodingAdventures.TestBootstrap.L0`) emitting TAP v14 (`# tf-lane: csharp`) via `dotnet run --project tests/CodingAdventures.NeuralNetwork.Tests/CodingAdventures.NeuralNetwork.Tests.csproj --disable-build-servers`.

## [0.1.0]

### Added

- Graph-native neural network primitives (`NeuralGraph`, `NeuralEdge`, `WeightedInput`, `NeuralNetworkPrimitives`, and XOR network fixture).
