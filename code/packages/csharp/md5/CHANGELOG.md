# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Ported tests off xUnit onto `csharp/test-bootstrap` (`CodingAdventures.TestBootstrap.L0`) emitting TAP v14 (`# tf-lane: csharp`) via `dotnet run --project tests/CodingAdventures.Md5.Tests/CodingAdventures.Md5.Tests.csproj --disable-build-servers`.

## [0.1.0] - 2026-04-16

### Added

- From-scratch MD5 implementation following RFC 1321
- One-shot `SumMd5` and `HexString` helpers plus `ToHex`
- Streaming `Md5Hasher` with copy, non-destructive digesting, and chunked update
