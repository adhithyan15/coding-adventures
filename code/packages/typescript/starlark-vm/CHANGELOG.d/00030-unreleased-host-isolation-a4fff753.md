## Unreleased: host isolation (CWE-1321, CWE-913)

### Security

- An untrusted program could reach host JavaScript objects. `d.__proto__`
  followed by `update()` polluted the host's `Object.prototype`, and
  `"".constructor`, `constructor`, `d["constructor"]`, `[]["constructor"]` and
  `len["implementation"]` returned host functions. Names, attributes, keys,
  keyword arguments, sequence indexes and `load()` symbols now resolve only
  against own entries (`src/isolation.ts`).
- Printing a built-in or an injected host object no longer shows host source
  code or fields.
- `"...".count(5)` no longer loops forever.
- Wrong argument types to built-ins and list methods raise `VMTypeError`
  instead of a host `TypeError`, and lists or dicts that contain themselves
  print as `[...]` or `{...}` and compare without overflowing the stack.
- `starlark-interpreter`'s mini VM is not covered by this change and is being
  fixed separately.

### Changed

- A sequence index or slice bound that is not an integer is a `VMTypeError`.
- Assigning outside a list's bounds is a `VMError` (it used to create a hole or
  a host property).
- A dict or function used as a dict key is a `VMTypeError` (unhashable).
- Built-ins, functions and iterators can no longer be subscripted or iterated.
- `dict.update()` accepts only a dict.
- Every string, list and dict method checks its argument count, and `format()`
  needs a value for every `{}`.
- Error messages use Starlark type names. `str()`, `%s`, `format()` and
  `print()` show a dict's entries instead of `[object Object]`.
- `MAKE_FUNCTION` accepts only compiled code from the running code's constant
  pool. A `def` from the current compiler, which pushes its operands in the
  other order, is now refused when defined instead of failing when called.
- Every jump target must be the index of an instruction, or one past the last
  (the end of the code); anything else is a `VMError`.
- A `lambda` returns its value. It used to return `None`.
- Nesting deeper than 1,000 and built text longer than 1,000,000 characters
  raise a `VMError` in `str`, `repr`, `print`, `%`, `format`, `join`, ordering
  and `==`.
- `min()` and `max()` of one argument require a list; `abs`, `range` and
  `enumerate` require numbers or ints (not bools); `hasattr` and `getattr`
  require a string name; `insert()` requires two arguments.
- `type(len)` is `"builtin_function_or_method"`, not `"dict"`.

### Added

- `tests/cwe-1321-host-isolation.test.ts`, including a property-based test
  using `@coding-adventures/pbt` (new dev dependency, in-repo).
