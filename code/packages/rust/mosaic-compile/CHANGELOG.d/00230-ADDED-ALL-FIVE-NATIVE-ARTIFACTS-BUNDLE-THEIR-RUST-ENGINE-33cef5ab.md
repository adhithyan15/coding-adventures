### Added - all five native artifacts bundle their Rust engine

Package mode accepts `--runtime-library <target cdylib>`. Compose copies the
selected `.dylib`, `.so`, or `.dll` into platform resources; Flutter registers
it as a bundled Dart code asset; Qt copies it beside the native executable and
into the CMake install tree; SwiftUI copies its dylib into the SwiftPM resource
bundle; XAML copies the selected DLL beside the WinUI executable. Their standard
bindings resolve the packaged engine, and `--profile native-complete
--emit-project` rejects a Compose, Flutter, Qt, SwiftUI, or XAML build that omits
it.

