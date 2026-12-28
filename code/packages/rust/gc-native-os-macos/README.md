# gc-native-os-macos

Current-thread stack bounds for macOS native GC.

The native runtime injects this component through the GC adapter contract. The collector operates on resolved root slots and conservative spans.
