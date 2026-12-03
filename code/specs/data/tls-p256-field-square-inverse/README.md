# TLS-F04h P-256 square/inverse evidence

`cases.json` pins the F04g field parameter, E/L boundary values and overlap,
zero inverse error, `p-2` exponent, deterministic nonzero sample stream, and
three named oracle mutations. Generated cases are derived at runtime instead
of stored as a large dump. Square outputs come from `divmod(a*a,p)`. Inverse
outputs come from `pow(a,p-2,p)` and are checked by the specified fixed-width
exponent recurrence, canonical range, and the multiplicative identity.

Before decoding, the checker reads at most 16,385 bytes, rejects fixtures over
16 KiB, and compares the exact fixture bytes against the separately hardcoded
SHA-256 `be8435f99b622554a9369522944975a9d8e0cbb0056dc4dba67eec9c9d6c3051`.
This binds the byte corpus independently of the parsed receipts.

Receipt rows are ordered ASCII fields separated by commas and terminated by LF.
Square boundary inputs are `a_hex,family_labels`; square outputs add
`quotient_hex,result_hex`. Inverse boundary inputs use the same format for the
twelve nonzero values and include the zero row with an empty family field.
Inverse outputs are `a_hex,inverse_hex,family_labels` or
`a_hex,error:zero_field_element,` with an empty family field. Sample input rows are `decimal_index,a_hex`;
sample output rows prefix each operation's output fields with that index.
Family labels join with `|` in E,L order.

Mutation receipt rows are `id,input_hex,expected,mutant`; the zero rejection row
uses `error:zero_field_element` and `value:<32-byte-hex>` markers for its
different result types.

The inverse recurrence performs 256 squarings and 128 multiplies for each
nonzero inverse. F04i's full candidate replay therefore makes 384 calls to
F04f multiplication for each inverse, and each F04f call uses a 512-step
reducer. Both package BUILD wrappers run the oracle first, normal boundary
tests for coverage, and the full 4,096-row replay in optimized mode. The Go
build-tool registers the fixture and oracle as exact external inputs for this
Rust package.

An earlier archived Linux feasibility run recorded the full ignored replay at
126.50 seconds in debug and 15.87 seconds in release after compilation. Its
scoped LLVM Tarpaulin run reported `126/126` production lines (100%). On the
refreshed F04i candidate, the normal Unix BUILD passed the bounded oracle,
fast boundary tests, mandatory optimized 4,096-row replay (15.56 seconds),
Clippy, rustdoc, and Tarpaulin (126/126). The Go exact fixture selector test
also passed. A disposable wrapper check confirmed that an F04h oracle exit 23
stops before Cargo. The Windows `&&` chain was statically checked; no Windows
host run was performed. These local results establish neither timing security
nor performance properties.

A later source-exact isolated offline check used the same four-package Rust
closure (`tls-p256-field`, `tls-limb-arithmetic`, `coding_adventures_sha256`,
and `coding_adventures_zeroize`) and a 14-package locked dependency graph. With
Rust/Cargo 1.100.0 and a task-local Cargo home, lock, and target, the F04b,
F04e, and F04h Python oracles passed first. The focused command
`cargo test --offline --release --locked -p tls-p256-field --lib full_f04h_receipts_replay -- --ignored --nocapture`
then passed one optimized test (four filtered) in 14.73 seconds on the exact
`3a4fda40a75922252f121edf201ac9c2b0efcfeb` package tree. The isolated target
and copied registry cache lived in tmpfs; no shared cache was modified. This
was not a full BUILD rerun: other package tests, Clippy, rustdoc, coverage, and
Windows were not rerun. The 14.73-second result is a local replay observation,
not a performance or security claim.

Run from the repository root:

```sh
python3 code/specs/data/tls-p256-field-square-inverse/oracle.py --check
```

The Python oracle is independent of the candidate replay. Together the bounded
oracle and candidate receipts do not prove all 256-bit inputs or establish
timing behavior, point validity, ECDH, TLS conformance, or cross-group claims.
