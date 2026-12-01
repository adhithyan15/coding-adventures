---
category: Python
---

# Schema cache snapshots must use exact type identity

The schema snapshotter first used membership in `(bool, int, str)` to recognize
JSON scalar types. Membership compares classes with equality, so a custom
metaclass could make a `str` subclass compare equal to `int`. That object then
passed the exact-built-in check without being detached, violating the cache
key's alias and input-boundary guarantees.

When a cache contract accepts only exact built-ins, compare `type(value) is
...` for each accepted type. Add a metaclass-equality regression so a coercible
subclass cannot silently enter the snapshot path.
