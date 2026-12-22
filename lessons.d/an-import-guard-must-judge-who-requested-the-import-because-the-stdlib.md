---
category: Python
---

# An import guard must judge who requested the import, because the stdlib's own lazy imports move between Python versions

`python/content_addressable_storage` proves its pure path acquires no native
resource provider by replacing `builtins.__import__` with a guard that refused
every `import os`, whoever asked. Main's scheduled full build failed on CI's
Python 3.15.3: 3.15 moved `import inspect` inside `dataclasses._add_slots`,
and `inspect.py` runs `import os`, so merely declaring
`@dataclass(frozen=True, slots=True)` made the guard blame the package. On
3.13 dataclasses imports `inspect` at module load, so the test's preload of
`dataclasses` hid the stdlib's `os` import before the guard went up.

Preloading `inspect` too would have fixed this release and left the next stdlib
reshuffle to break it again. Rewriting the package's dataclasses with
hand-written `__slots__` would have changed product code to placate a test.
Instead, attribute each import to its requester: take the module name from the
calling frame's globals (`sys._getframe(1).f_globals`) and from the `globals`
argument, and apply the package's rules if either names the package. Give the
package an allowlist rather than a denylist. A denylist of `os` is bypassed by
`import inspect` then `inspect.os`, by `importlib.import_module`, or by a
relative `__import__` anchored on a spoofed `__package__`. Resolve relative
imports the way importlib does before judging them.

Pin it with two kinds of test. First, a regression that rebuilds the 3.15 shape
on any version: pop `inspect` from `sys.modules` and wrap `_add_slots` in a
function whose globals are the `dataclasses` module. Assert that the simulation
was really exercised, which here means the guard recorded `('inspect', 'os')`.
Second, negative controls that plant hostile imports in a temporary copy of the
package and expect the guard's own message, together with an unmodified-copy
control that must pass. Without that control, a broken copy would make every
hostile case "fail" vacuously. An import guard still cannot see attribute walks
such as `typing.sys.modules['os']`. Leave those to static capability analysis
rather than claiming the runtime guard covers them.
