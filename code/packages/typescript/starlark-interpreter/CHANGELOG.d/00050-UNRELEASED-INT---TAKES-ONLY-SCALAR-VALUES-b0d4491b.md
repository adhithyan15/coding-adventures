## Unreleased - int() takes only scalar values

### Security

- `int()` called `Number()` on any value, which joins a whole list past the text
  cap: 26 doublings of `[""]` ran for tens of seconds (CWE-770).

### Changed

- `int()` accepts an int, bool, float or string. A list, dict, function, `None`
  or no argument raises `TypeError`; `int(None)` used to return 0.
