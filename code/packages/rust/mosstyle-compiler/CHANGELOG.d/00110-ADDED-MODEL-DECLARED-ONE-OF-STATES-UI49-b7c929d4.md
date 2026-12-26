### Added - model-declared `one-of` states (UI49)

- Added model-neutral `SlotStateAxis` input and model-aware compile entry points.
- Styles may use values declared by a component's `one-of` slot as states, and
  the backend-neutral IR/JSON records the owning slot on each such state.
- Compilation rejects values that collide with built-in states or are declared
  by multiple slots. Existing model-free entry points and built-in state JSON
  remain unchanged.

