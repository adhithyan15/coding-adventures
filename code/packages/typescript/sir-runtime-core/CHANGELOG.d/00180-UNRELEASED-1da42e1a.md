## [Unreleased]

### Security

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.

### Added (#18798)

- `Closure.arity` and `makeClosure(fn, captures, arity)` record the declared parameter count on `Closure` handles so method dispatchers can distinguish 1-parameter blocks from multi-parameter blocks.

### Added (#18496 item 4)

- `iadd(a, b)` — in-place addition for `+=`. Mutates arrays in place, preserving object identity across aliases, and delegates to `add(a, b)` otherwise. Registered under `"+=" : iadd` in `builtins` table.

### Added (#18496 item 2)

- `mod(a, b)` — floored binary modulo matching Python and Ruby `%` semantics (`r = a - b * floor(a / b)`).
  Registered under `"%" : mod` in `builtins` table. Raises typed `ZeroDivisionError: divided by 0` on zero divisor.

### Added (#18496 item 1)

- `setDisplayConvention("python")` sets `toDisplay(true)` to `"True"`, `toDisplay(false)` to `"False"`, and `toDisplay(null)` / `toDisplay(undefined)` to `"None"`.

