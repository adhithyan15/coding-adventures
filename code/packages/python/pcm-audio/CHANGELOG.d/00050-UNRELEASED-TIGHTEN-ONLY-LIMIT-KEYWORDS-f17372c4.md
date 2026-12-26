## Unreleased — tighten-only limit keywords

### Changed

- Constructors and parsers take optional keyword `max_samples` / `max_wav_bytes` that can only tighten the built-in caps; tests use them instead of patching module constants (CI-S16, #22857).

