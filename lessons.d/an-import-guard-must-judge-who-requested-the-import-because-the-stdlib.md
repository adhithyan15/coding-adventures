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

Attribution opens new doors, and the first version of this fix walked through
three of them. Close them explicitly:

- **Lying builtins.** Accept only exact `str` names and `fromlist` items, and
  exact `dict` globals, read with `dict.get`. A `str` subclass whose `__eq__`
  always matches, or a `dict` subclass whose `.get` lies about `__package__`,
  can satisfy the guard while importlib loads `os`.
- **Borrowed identity.** Do not believe a frame that merely claims to be the
  stdlib. `exec("import os", {'__name__': 'inspect'})` does that. So does a
  string annotation evaluated by `typing.get_type_hints` after the package
  sets `__module__ = 'typing'`. Trust a stdlib requester only when the frame
  is that module's own file in that module's own `__dict__`. While a package
  frame is anywhere on the stack, allow only reviewed (requester, module)
  pairs, and only while the requester is mid-import. Assert at the end that
  every recorded stdlib request is on the reviewed list.
- **Partial name checks.** Check every dotted component below the package,
  not only the last one. Otherwise `pkg.filesystem.nope` loads the adapter.

Pin it with two kinds of test. First, a regression that rebuilds the 3.15 shape
on any version: pop `inspect` from `sys.modules` and wrap `_add_slots` in a
function whose globals are the `dataclasses` module. Assert that the simulation
was really exercised, which here means the guard recorded `('inspect', 'os')`.
Second, negative controls that plant hostile imports in a temporary copy of the
package and expect the guard's own message, together with an unmodified-copy
control that must pass. Without that control, a broken copy would make every
hostile case "fail" vacuously. Run each new control against the previous guard
too, to show that it would have leaked.

An import guard still cannot see attribute walks such as
`typing.sys.modules['os']`. Nor can it see a deliberate forgery of a reviewed
requester's code and namespace. Leave those to static capability analysis,
which should also flag `__module__` assignment, `exec`/`eval`/`compile`, and
evaluators that take a namespace. Do not claim the runtime guard covers them.
