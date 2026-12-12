# Virtual I/O profiles (Python)

`virtual-io-profiles` contains two pure HOS03 policy reducers:

- `VirtualReadinessProfile` models virtual descriptors whose readiness remains
  visible until a simulated consume or readiness change.
- `VirtualCompletionProfile` models submitted requests that become queued
  results only when virtual time advances, then dequeue once.

State, descriptors, requests, and effects are frozen dataclasses containing
tuples. A reducer returns a new immutable state and ordered effect records; a
semantic rejection returns the original state unchanged. Malformed data raises
`ValueError` before any state can be changed. `to_json()` methods provide fresh
JSON-compatible values for an engine boundary.

The package is standard-library-only at runtime. It does not import the HOS03
machine, read fixtures, access the clock, or use sockets. The fixture adapter
under `code/specs/fixtures/virtual-io-v1/test-adapters/python/` is external and
connects these reducers to the separately built HOS03 machine only for replay.

```python
from virtual_io_profiles import VirtualReadinessProfile

profile = VirtualReadinessProfile()
state = profile.initial_state()
opened = profile.apply(
    state,
    "descriptor.open",
    {"id": "sock-a", "interest": ["read"], "writable": False},
)
print(opened.state.to_json())
```

Run the package tests and shared fixture adapter with the repository's `BUILD`
command from this directory.

An exact empty `clock.tick` stimulus is a policy no-op for both profiles: it
returns the same virtual state and no effects. The HOS03 `Machine` still records
the consumed stimulus and advances its logical tick and history. A nonempty
`clock.tick` data record is malformed.
