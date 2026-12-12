# TLS fixed-width limb arithmetic: finite model miter

This note defines the scope of TLS-F03d1. It uses the existing Rust
`bit-blaster`, `cdcl-sat`, and `drat-check` APIs to check finite fixed-width
circuits against the F03a add-with-carry and true-borrow equations. It is a
model-only certificate check. It does not lower, execute, or prove the F03c
Rust implementation.

## Domains and equations

For each checked width `w ∈ {4, 8, 32, 64}`, let `B = 2^w`, `a,b ∈ [0,B)`,
and `q ∈ {0,1}`. Each circuit input consists of all `2w+1` bits of `(a,b,q)`;
therefore the complete domain has exactly `2^(2w+1)` assignments.

The widened addition circuit computes `T = zext(a) + zext(b) + q` in `w+1`
bits. Its low `w` bits are the result and bit `w` is `carry_out`. The separate
bit-serial circuit uses, from least to most significant bit,

```text
p_i = a_i XOR b_i
s_i = p_i XOR c_i
c_(i+1) = (a_i AND b_i) OR (p_i AND c_i),   c_0 = q
```

The miter is true exactly when any result bit or the final carry differs.

The widened subtraction circuit computes `D = zext(a) - zext(b) - q` in
`w+1`-bit two's-complement arithmetic. Since `-B ≤ D ≤ B-1`, this width
represents the full signed difference. The low `w` bits are the result and
the top bit is the actual borrow, including `D = -B`, whose result is zero
and borrow is one. The separate serial circuit uses

```text
p_i = a_i XOR b_i
d_i = p_i XOR r_i
r_(i+1) = ((!a_i AND b_i) OR (!p_i AND r_i)),   r_0 = q
```

The subtraction miter is true exactly when any result bit or the final true
borrow differs. It does not reinterpret borrow as a CPU carry flag.

## Certificate procedure

For each operation and width, assert the miter in a Tseitin CNF, solve with
DRAT recording enabled, require `UNSAT`, and pass the solver's DRAT text to
`drat-check` against the exact DIMACS serialization of that same CNF. A result
counts only when the checker accepts. Receipts bind the operation, width,
domain cardinality, CNF SHA-256, DRAT SHA-256, solver result, and checker
result. The test reruns the miter construction and check; it does not require
large checked-in proof dumps.

Non-vacuity controls force observed result bit zero and the observed outgoing
bit to zero in each operation's miter. Each mutant must be `SAT`; its decoded
input assignment is checked against a separate host-integer oracle for the
pinned width and operation. The model must contain exactly `2w+1` distinct
symbolic input bits. A counterexample is not a certificate for the unmutated
miter. An empty/truncated DRAT proof must be rejected against a real pinned
miter CNF.

## Claim and linkage boundary

The test may report only a DRAT-kernel-checked finite bit-vector model miter
for the exact widths and domains recorded. It makes no A2/PIF, VER31 rung,
source-to-model, public-package behavior, timing, or compiler claim. F03c's
current Rust source is outside VER25a/VER25b: WIR has no `u128`, the Rust AST
and lowering do not support the candidate's `Result`/custom enum and result
struct surface, and WIR symbolic execution rejects remainder. This item does
not widen those backends or change candidate source. Any source-linkage work
is a separate prerequisite-owned child.
