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
- That changes the source `op_conformance` compiles, not only its home. Its
  inline `BasicRuntime` had `println` alone; the shared file also has the input
  methods. Its inline `BFRuntime.getchar` was `return 0`; the shared one reads
  `System.in`. The cases behave the same only because `Command::output()` gives
  the child a null standard input, so every read is end of input, which is 0.
- The `sim/jvm` tests assert their exact counts (115 passing cases; 418 nib rows
  agreeing, 393 of them passes) instead of only printing them.
- `jvm_class_machine_differential` checks that every opcode the back end can
  emit is in the machine's `FORMS`, and has a negative control for the skip
  line: a reporter using `eprintln!` is hidden by test capture.

### Found

- Six nib rows are recorded as `jvm` `compile-error` only because
  `nib_conformance`'s own launcher adds a `(V)V` method reference for a `void`
  entry. The emitted classes load and run.
- Six other nib rows are real: both arms of an `if` return and the emitted
  `goto` targets the end of the method.
