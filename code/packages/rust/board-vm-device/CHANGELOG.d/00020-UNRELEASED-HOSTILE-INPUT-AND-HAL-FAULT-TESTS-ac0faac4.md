## Unreleased — Hostile input and HAL fault tests

- `tests/hostile_input.rs`: garbage, mutated, truncated and oversized frames; refused uploads and modules; random programs; HAL and cleanup faults, each followed by proof the endpoint is still usable.
- `tests/unadvertised_capability.rs`: a capability the descriptor does not advertise is refused even when the HAL supports it.
