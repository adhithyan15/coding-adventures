# Changelog

## 0.1.1 — Unreleased

- Consume the bounded HF04 corpus, use a full 128-bit length counter, and keep streaming storage to one partial block.
- Port the test suite off xUnit and coverlet onto `CodingAdventures.TestBootstrap` (`L0` TAP v14 runner).

## 0.1.0

- Add a native C# SHA-512 package implemented directly from FIPS 180-4.
- Include one-shot hashing, lowercase hex output, streaming snapshots, copy support, and xUnit coverage.
