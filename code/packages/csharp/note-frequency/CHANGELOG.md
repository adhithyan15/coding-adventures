# Changelog

## [Unreleased]

- Ported tests off xUnit onto `csharp/test-bootstrap` (`CodingAdventures.TestBootstrap.L0`) emitting TAP v14 (`# tf-lane: csharp`) via `dotnet run --project tests/CodingAdventures.NoteFrequency.Tests/CodingAdventures.NoteFrequency.Tests.csproj --disable-build-servers`.

## [0.1.0]

- Added the initial note-to-frequency package.
- Added note parsing for natural notes plus single sharps and flats.
- Added equal-tempered frequency mapping anchored at `A4 = 440 Hz`.
- Added tests that lock down the shared parity vectors across language ports.
