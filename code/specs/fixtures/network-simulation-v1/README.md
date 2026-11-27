# Deterministic network simulation fixtures, version 1

These language-neutral scenarios pin virtual-clock, delivery, ordering, and
trace behavior for the NET08 link simulator. `cases.json` contains required
valid scenario IDs and their exact results. `invalid.json` lists representative
bad inputs and the error categories implementations must reject. Keep the case
IDs and schema in sync with `code/specs/NET08-network-simulation.md`.
