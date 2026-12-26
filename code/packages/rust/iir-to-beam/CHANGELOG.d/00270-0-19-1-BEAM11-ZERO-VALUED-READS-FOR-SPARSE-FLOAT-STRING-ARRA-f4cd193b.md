## 0.19.1 - BEAM11: zero-valued reads for sparse float/string arrays

`array_get` on an ets-backed `array<f64>` or `array<str>` now checks the
declared `[Table | Length]` handle bounds and uses `ets:lookup_element/4` to
return `0.0` or `[]` when an in-range key has never been written. Negative and
upper-bound reads still raise `badarg`; allocation stays O(1), and `array_len`
continues to report the declared length. This closes VM-071 without the
proposed O(N) pre-population or additional GC-sensitive allocation calls.

The macOS PR run exposed an intermittent upper-bound mismatch: the BEAM10
allocation path carried `N` in a scratch X register across `ets:new/2`.
Allocation now reserves an initialized Y stack slot for `N` and reloads it
after the call, so the handle's extent survives call clobbering.

The previous real-Erlang unset-read trap test now asserts `0.0`. New direct
float/string boundary tests and the six sparse ALGOL array-by-value sources
execute on real Erlang. The package's full backend suite, BEAM10 array-length
suite, and Clippy remain the validation gates.

