---
category: Testing & coverage
---

# A verification profile must state its fixture dimensions and nested test locators

A test name does not identify every capacity used by its fixture. Read the actual type alias and constructor before recording the input domain: observer capacity, internal unit board capacities, and public integration capacities are separate dimensions. Do not transfer a bound from one fixture to another.

For nested Rust integration tests, record the module-qualified function name, test file, and line. A leaf function name may be valid Rust while still being ambiguous in a review map. A package-wide command identifies the suite but does not replace each row's evidence locator or establish a test result.
