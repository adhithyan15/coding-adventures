- `BabySimulator` implementing the `Simulator[BabyState]` SIM00 protocol:
  - `reset()` — CI←31, A←0, store←zeros, halted←False
  - `load(program, origin=0)` — decode 4-byte little-endian chunks into
    store words; origin is in *word* units (0–31)
  - `step()` — pre-increment CI, fetch store[CI], decode S/F, execute,
    return `StepTrace`
  - `execute(program, max_steps=10_000)` — reset + load + step loop
  - `get_state()` — return immutable `BabyState` snapshot
