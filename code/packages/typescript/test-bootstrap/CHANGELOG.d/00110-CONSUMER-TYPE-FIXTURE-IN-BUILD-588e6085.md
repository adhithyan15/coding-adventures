### Consumer type fixture in BUILD

- Added a strict, no-emit consumer type fixture to both platform BUILD files. Runtime strip-types tests do not type-check constructor call sites; the fixture verifies accepted constructor variants and rejects non-Error `toThrow` arguments and non-constructible `toBeInstanceOf` values.
