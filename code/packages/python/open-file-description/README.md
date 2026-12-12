# Open file descriptions (Python)

`open_file_description.OpenFileDescriptionTable` is a pure, deterministic
in-memory implementation of HOS04b. Descriptor-number mappings belong to
tables; offsets and reference counts belong to open descriptions. `dup` and
`dup2` share one description, while separate `open` calls create separate
descriptions even for the same opaque `objectId`.

The library performs no filesystem or host I/O. It accepts exact JSON-shaped
Python values, rejects booleans where integers are required, and validates
whole candidate snapshots before committing transitions. `snapshot()` returns
a detached canonical value; `restore()` validates by replaying successful
history rather than repairing imported state.

The library API consumes already-parsed Python values and requires exact
`int` objects for integer fields (never `bool` or `float`). The fixture-side
JSON adapter parses number tokens as `Decimal` and converts only exact,
in-range integral tokens, so `1`, `1.0`, and `1e0` agree without rounding a
fraction such as `9007199254740991.1` into an accepted safe integer.

Run `bash BUILD` from this directory to execute unit tests, lint, and the
external shared-vector replay. The replay adapter reads the canonical
`descriptors.json`; it is not imported by the package.
