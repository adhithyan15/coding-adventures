---
category: Testing & coverage
---

# Register dynamic modules before executing their dataclasses

The D197 checker constructed a Python module with `module_from_spec` and
called `exec_module` without adding it to `sys.modules`. Python resolves
postponed dataclass annotations through that registry. Register the module
under its spec name before execution, and use the same loader for the
missing-file control.
