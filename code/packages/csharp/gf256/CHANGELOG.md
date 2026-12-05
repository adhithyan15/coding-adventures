# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Ported test suite off xUnit and coverlet onto `CodingAdventures.TestBootstrap.L0` (TAP v14)

## [0.1.0] - 2026-04-16

### Added

- GF(2^8) arithmetic over the Reed-Solomon polynomial `0x11D`
- Public log and antilog tables plus add, subtract, multiply, divide, power,
  and inverse operations
- Parameterizable `Gf256Field` for alternate polynomials such as AES `0x11B`
