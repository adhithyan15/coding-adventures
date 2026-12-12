# Changelog

## [Unreleased]

- Port test suite off external xUnit / NuGet packages onto the zero-dependency `csharp/test-bootstrap` Level 0 TAP v14 harness (`PORT-CS-03`).

## 0.1.0

- Add a native C# CSPRNG package backed by the operating system entropy boundary through `RandomNumberGenerator`.
- Include random byte buffers, fill helpers, random `uint`/`ulong`, validation, and xUnit coverage.
