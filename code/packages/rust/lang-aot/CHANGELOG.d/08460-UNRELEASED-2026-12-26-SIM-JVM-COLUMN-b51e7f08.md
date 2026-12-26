### Added

- `sim/jvm` in `op_conformance` (LANG110, #23609): the class bytes `java` gets,
  loaded, verified and run by `jvm-class-machine`. 115 cases pass. 19 are
  `unmodelled` (`java.math` float digits and `Math` transcendentals) and are
  listed; none is counted as a pass.
- A `sim/jvm` agreement test in `nib_conformance`, by verdict class against the
  committed `jvm` cells.
- `jvm_class_machine_differential`: the machine against real `java`, with a
  visible `not-run` line when the JDK is absent.

### Changed

- `op_conformance` and `lang_matrix` compile the `env.*` helpers from
  `jvm-class-machine/helpers/`, the files the machine's shim rows pin.

### Found

- Six nib rows are recorded as `jvm` `compile-error` only because
  `nib_conformance`'s own launcher adds a `(V)V` method reference for a `void`
  entry. The emitted classes load and run.
- Six other nib rows are real: both arms of an `if` return and the emitted
  `goto` targets the end of the method.
