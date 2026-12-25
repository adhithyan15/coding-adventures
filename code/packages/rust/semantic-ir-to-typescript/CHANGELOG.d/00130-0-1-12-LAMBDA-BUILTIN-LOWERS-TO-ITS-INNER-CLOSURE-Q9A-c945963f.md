## 0.1.12 — `lambda` builtin lowers to its inner closure (Q9a)

First item of the structural-builtin follow-up tranche (Q9) the Q8d audit
flagged.  Ruby `lambda { … }` / `->(x){…}` reach this backend as
`BuiltinCall("lambda", [MakeClosure])`.  The lambda *is* its closure value, so
`emit_builtin_call` now emits the inner `MakeClosure` directly (rendering
`new __Sir.Closure(...)`) instead of routing through the eager `callBuiltin`
dispatch — there is no separate `lambda` runtime helper, the closure already is
the result.  Reuses the existing `MakeClosure` emission and `Closure` runtime
type; no runtime change.  Direct-SIR test
`lambda_builtin_lowers_to_inner_closure_ts`.

