## [Unreleased]

- KILN-S15: emit labeled per-command wall and Bash-accounted CPU times for the existing macOS SwiftUI/Rust and Flutter iOS acceptance commands. Keep all app assertions and gates unchanged; Bash 3.2 may omit a timer when a command fails under `errexit`. This adds measurement evidence and makes no speed claim.
