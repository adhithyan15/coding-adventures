---
category: Python
---

# Public Python stubs need import-order and annotation lint

A stub can be small and still create avoidable integration noise when its
export import is appended after `__all__` or collaborators use `Any` despite
the package's narrow `object` boundary. Put exports with module imports and run
Ruff on stub plus regression files before recording a clean RED.
