# Changelog

- Unreleased: full reference port (struct types, GC/reference/table64/memory64 shapes, element modes 0/1/2/5, data modes 0/1/2, data-count section, canonical section order, size-mismatch and func/code-length cross-checks, locals cap). Errors now carry reference-compatible messages and absolute offsets.
- 0.1.0: Initial Dart parser for core WebAssembly binary modules.
