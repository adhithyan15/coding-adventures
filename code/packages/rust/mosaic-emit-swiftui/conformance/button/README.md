# Headless SwiftUI Button check

This harness compiles the actual generated SwiftUI toolkit Button against a
small SDK fake. It loads the same authored stories as MosaicBook and inspects
the recorded native Button call. It checks the accessibility label and
identifier, enabled state, font size, padding, opacity and dispatched action.
It also verifies that a render with no recorded Button fails inspection.

From this crate, run the check with a local Mosaic compiler and Swift toolchain.

```sh
./conformance/button/check.sh /absolute/path/to/mosaic-compile
```

The module implements only the SDK operations used by the generated Button.
This is a headless translation check. The MosaicBook Native app separately
exercises a real window, macOS accessibility and pointer activation.
