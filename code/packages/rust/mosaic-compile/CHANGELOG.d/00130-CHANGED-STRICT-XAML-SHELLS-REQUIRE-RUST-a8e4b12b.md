### Changed - strict XAML shells require Rust

`mosaic-compile pkg --backend xaml --emit-project --profile native-complete --runtime-library <target dll>`
now emits a runtime-required WinUI application shell. It loads the standard
.NET binding before activation, validates required MIL props, routes events
through Rust, and contains no reflection-host or generated sample-value path.

