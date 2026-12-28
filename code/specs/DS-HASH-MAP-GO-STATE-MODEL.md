# Go HashMap observable state profile

The current Go `hash-map` package is a generic byte-key adapter over Go's
built-in `map[string]Entry[V]`. It does not implement DT18's separate-chaining
or open-addressing algorithms. This item verifies the existing public
interface and ownership behavior; collision strategy, cache behavior and
measured variants remain separate work.

## Current contract

- Key identity is exact byte content. Nil and empty byte slices both identify
  the empty key; embedded NUL and bytes above 127 are ordinary key bytes.
- `Set` copies its input key before storing it. `Keys`, `Entries` and `Clone`
  return independent key-byte storage. `Keys` and `Entries` sort by ascending
  raw byte lexicographic order. `Clone` has independent map membership.
- Generic values `V` are assigned normally: a pointer, slice or map inside
  `V` is not deeply cloned. Only byte keys have the ownership guarantee above.
- `Get` returns `(zero, false)` for missing keys. `Delete` reports whether an
  entry existed. `Set` overwrites by key identity. `Clear` removes all entries.
  A non-nil zero-value `HashMap[V]` is usable.
- Existing nil-receiver queries (`Get`, `Has`, `Size`, `Keys`, `Entries`) and
  `Clone` return empty results; `Set` and `Clear` on a nil receiver panic.
  This item characterizes those legacy outcomes without changing them.
- This type does not synchronize concurrent calls. A separate thread-safe
  wrapper/profile is future work.

## Bounded verification plan

An independent byte-slice association-list model will check after every
prefix of all 8-action histories of length 0 through 5: 37,449 histories
and 181,896 non-empty prefixes. The action alphabet contains Set on nil,
empty, ASCII and binary keys with overwrites, Delete, and Clear. Every state
check compares Get/Has/Size and sorted Keys/Entries against the model.
Directed tests cover input/output key mutation, clone independence, zero
value and nil-receiver behavior. Longer deterministic histories and native
byte fuzz will replay bounded operations, including binary-key deletion and
clone mutation. A separate Go module will import the package via local
`replace` and exercise its public API.

These finite tests and Go's race build do not prove unbounded behavior or
thread safety. SAT does not add useful evidence to this stateful wrapper
contract; no solver or registry publication is claimed.
