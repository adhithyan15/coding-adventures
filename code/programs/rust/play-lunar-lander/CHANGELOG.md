# Changelog

All notable changes to `play-lunar-lander` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - Unreleased

### Added
- Initial playable terminal CLI binary (`src/main.rs`) and pure testable
  parser/guidance/session library (`src/lib.rs`) driving `lunar-lander` and
  `paint-vm-ascii`.
- Live `5x76` ASCII telemetry HUD rendered every step through
  `lunar_lander::to_paint_scene` and `paint_vm_ascii::render`.
- Support for `--seed <N>`, `--demo`, `--auto-land`, `--scripted`, and
  `--help`, plus deterministic fixed-point closed-loop guidance achieving a
  `LandingOutcome::Perfect` touchdown in `--demo`/`--auto-land`.
- Bounded `BufRead` line reader (`MAX_INPUT_LINE_BYTES = 4096`,
  `MAX_LINE_DRAIN_BYTES = 1_048_576`), bounded consecutive invalid-input
  retries (`MAX_INVALID_ATTEMPTS = 1_024`), `std::env::args_os()` non-UTF-8
  CLI handling, `BrokenPipe`-safe stdout/stderr writes, and strict
  command validation with zero `unsafe`, zero `.unwrap()`, zero `.expect()`,
  and zero `panic!` in `src/`.
- Integration test suite (`tests/integration.rs`) and hostile-input CLI/parser
  test suite (`tests/hostile_inputs.rs`).
