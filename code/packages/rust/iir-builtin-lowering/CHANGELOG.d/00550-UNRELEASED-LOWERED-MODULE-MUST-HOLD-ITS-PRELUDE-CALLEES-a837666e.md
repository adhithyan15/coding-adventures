## Unreleased — 2026-12-26 — An already-lowered module must hold the prelude functions it calls

`lower_core_io` accepted a `call` of a shipped prelude function that the module did not hold. It now refuses it with the new `CoreIoError::MissingPrelude`.
