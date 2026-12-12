---
category: Python
---

# A Python parser boundary should inspect the actual input type instead of a spoofable `__class__`

HWEB26 used `isinstance(source, str)` to enforce its input contract. A hostile
object can define a `__class__` property that raises or reports `str`, causing
the check to execute user code or bypass the intended `TypeError`.

Use `issubclass(type(source), str)` when the contract accepts real `str`
subclasses. It examines the object's actual type without consulting its
spoofable attribute. Keep a regression case with a raising `__class__`
property, and verify genuine string subclasses remain accepted.
