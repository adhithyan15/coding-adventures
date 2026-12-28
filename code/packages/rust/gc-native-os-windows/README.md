# gc-native-os-windows

Current-thread stack bounds for Windows native GC.

The native runtime injects this component through the GC adapter contract. The collector operates on resolved root slots and conservative spans.
