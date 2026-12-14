# Changelog

## 0.1.0 — Standalone Go Indian Classical Music Theory & MPE Exporter

- Implement pure Go 1.26 leaf module (`capabilities: []`) with full API and
  behavioral parity with `code/packages/rust/indian-music-theory` and `IND01`.
- Add 22-Shruti exact rational engine with checked 64/128-bit arithmetic and
  iterative Euclidean GCD reduction (`GcdU64`, `GcdU128`).
- Add iterative, zero-regex Scala `.scl` parser and 22-Shruti `.scl` exporter.
- Add all 10 Hindustani Thaats, algorithmic 72 Carnatic Melakartas, and 17
  canonical Ragas.
- Add 12 canonical Talas, Laya/Layakari subdivisions, and deterministic
  Sam-landing Tihai solver (`TihaiSolve`, `FindTihaiCandidates`).
- Add bounded Meend, Gamaka, Andolan, and Kan-Swar curve generators and MPE
  MIDI 1.0 byte stream exporter.
- Bundle byte-identical `indian-music-theory.warrant` and full unit, Warrant
  example/claim, hostile-input, SplitMix64 PBT, and concurrent `-race` test
  suites.
