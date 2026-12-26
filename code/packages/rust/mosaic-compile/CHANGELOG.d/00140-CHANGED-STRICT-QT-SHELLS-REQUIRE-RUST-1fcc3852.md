### Changed - strict Qt shells require Rust

`mosaic-compile pkg --backend qt --emit-project --profile native-complete --runtime-library <target cdylib>`
now emits a runtime-required Qt application shell. It validates the standard
QObject binding and required MIL props before QML construction, maps runtime
props to generated QML names, and contains no optional-host event path.

