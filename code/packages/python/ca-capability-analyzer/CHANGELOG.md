# Changelog

## Unreleased - Port tests off pytest onto python/test-bootstrap

- Ported the test suite off `pytest` / `pytest-cov` onto the zero-dependency `coding_adventures_test_bootstrap` TAP v14 harness: every module under `tests/` runs standalone and `tests/run_tests.py` registers all of them into one deterministic `Suite`. All 51 tests are preserved with identical assertions.
- `pytest.raises` / `pytest.MonkeyPatch` became the shared `raises(...)` / `MonkeyPatch` and test collection became `register_namespace`, all imported from `coding_adventures_test_bootstrap`. The small `tests/_scratch.py` (`@scratch`) supplies each test its `tmp_path` via `tempfile.TemporaryDirectory` (patches are undone before the directory is removed) and captures stdout/stderr per test. Tests still write only inside temp directories and read only the repo packages they already scanned.
- `BUILD` / `BUILD_windows` run `tests/run_tests.py` with `PYTHONPATH` including `../test-bootstrap/src`; removed `pytest`, `pytest-cov` and `[tool.pytest.ini_options]` (the former `--cov-fail-under=95` gate is no longer enforced by the build).

## Unreleased - Cross-stack Phase 3 Music/DAW/Synth/Indian-Classical audit (VER-W17-B)

- Added `test_cross_stack_real_phase3_music_packages_pass_strict` regression test in `tests/test_hostile_inputs.py` verifying all 13 Python Phase 3 packages pass `analyze_package(..., strict=True)` with zero capabilities and zero findings.

## Unreleased - Cross-stack Music/Audio/DSP capability audit (VER-W9-D)

- Expanded Spec 13 capability detection and normalization in `types.py`, `manifest.py`, and `scanner.py`: added `env:read`, `env:write`, `time:read`, `time:sleep`, `rand:read`, and `thread:spawn`, plus `cffi`, `marshal`, `yaml.unsafe_load`/`yaml.full_load`, `__import__`, dynamic `importlib.import_module`, and `os.*`/`shutil.*`/`Path.*` operations.
- Hardened `os.open` flag inference (`os.O_RDONLY | getattr(os, ...)`), `Path` vs `str.replace` receiver disambiguation, segment-based `CWE-22` `..` traversal checks, depth-guarded `CWE-674` recursion exemption, duplicate JSON key rejection in `load_manifest`, and `--dir` CLI parity in `cli.py`.
- Added `tests/test_hostile_inputs.py` and `tests/test_pbt.py` (SplitMix64 PBT + cross-stack regressions).

## 0.1.0 - 2026-11-15

### Added
- Pure Python AST-based static capability analyzer (`coding_adventures_ca_capability_analyzer`).
- Canonical capability mapping for `fs:read`, `fs:write`, `net:client`, `net:server`, `process:exec`, `ffi:unsafe`, `dynamic:eval`, and `regex:re`.
- `required_capabilities.json` loader with fail-closed default deny enforcement.
- Static CWE detectors for CWE-1333 (ReDoS / `re`), CWE-674 (uncontrolled recursion), CWE-78 (command injection sinks), CWE-94 (dynamic evaluation sinks), and CWE-22 (path traversal).
- CWE-400 bounds on directory walking (`MAX_FILES`, `MAX_FILE_BYTES`) and AST traversal (`MAX_AST_NODES`).
- CLI tool `ca-capability-analyzer` supporting human-readable output, `--json`, `--strict`, and exit codes.
- Complete self-analysis verification (`fs:read` capability matching self manifest).
