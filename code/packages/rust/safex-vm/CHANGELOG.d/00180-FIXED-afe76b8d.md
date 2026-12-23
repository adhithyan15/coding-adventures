### Fixed

- **Unmetered work in `text up to` (CWE-407, CWE-400, CWE-1333).** The longest
  stop's byte and character lengths were found by scanning every automaton
  state, at every input position, in the VM and in the ambiguity search. One
  131,000-letter stop on 1 MiB made `find` take 16 s while metering about 3
  million of its 100 million steps. Both lengths are now computed once, when
  the automaton is built, and the program validator checks them.
- `ambiguity: reject` now refuses a `NotApplicable` analysis itself
  (`SFX-IR-007`), instead of relying on the header check to keep it away.
- The package description and crate header no longer say milestone M1.
- SAFEX21 §5: the "As built" blocks no longer split the deduplication-safety
  sentence, and the metering text says what the meter does not count.

### Added

- Hostile case: a 131,000-letter stop on 1 MiB under both match policies, with
  exact step and decode counts.
- Hostile suite **pace** watch: a matching call may take 2 s plus 500 ns for
  each step or decoded scalar it is known to have charged. Run against the old
  code it fails on the case above. It does not cover `compile`, the matrix of
  budget settings on a ten-byte input, or unmetered work below the 2 s floor.
