# `brick-kit`

The library layer of the Ingot **brick kit** (ING05 slice K1a): everything a brick and a chip
need *around* the brick receipts that `hw-proof` reads and writes.  It is a **pure library: bytes in,
verdict out**.  It opens no file, builds no netlist and writes no receipt; the proofs program does
that and hands this crate the bytes.

A *brick* is a reusable hardware block (an adder, a register file) whose proofs are filed under the
brick, so a second chip can **cite** them instead of re-proving them.  Think of a gauge block in a
machine shop: it is trusted because it was calibrated against a standard, the calibration is
written down with the block's serial number, and the certificate is void the moment the block is
ground down.  The serial number here is the digest of the brick's exact netlist.

## Where it fits

```text
  builder crates                 brick-kit (this crate)                     hw-proof
  hnl-bricks-comb / -mem                                                    (hw_proof::brick)
  module names, params   ---->   Params, BrickKey, slug
                                 blob encodings (ROM image, decode table)
                                 Registry: kind, declared invariants,  ---> BrickSpec for gen_brick
                                   slug and module-name checks
  chip crate (bricks.lock) --->  lock reader, check_lock (ING05 2.5)   ---> verify_claims, verify_cite
  brick-versions.lock    ---->   check_versions (a netlist edit needs a vN bump)
```

Depends on `hw-proof` (it **reuses** the `brick-claim` and `brick-cite` readers, the
`claim-sha` and the required-obligations check; there is no third receipt parser) and on the
in-repo `sha256`.  Slice K3 (templates, the `brick-proofs` program, `conform`) builds on it.

## What is in it

| module | what |
|---|---|
| `key` | `BrickKey` = `(name, version, params, module-sha)`; `Params` builds the canonical `key=value;...` string; the slug and the row-id prefix |
| `blob` | canonical encodings and digests of a ROM image (trailing zero words trimmed; the digest does not bind depth or exact data width, so a ROM brick's params carry both as their own keys) and a decode table (sorted, aligned, no overlap) |
| `names` | `check_module_names`: a builder's module names are pure and injective in the parameters |
| `registry` | `Registry` / `Registration`: kind, declared invariants, parameter sets; refuses equal slugs, shared module names, malformed parts; `compare_claim` holds a claim against it |
| `lock` | `bricks.lock` reader and writer: a `brick-cite` line with the verb `brick`, strict, with a size and line cap |
| `check` | `check_lock`: steps 0 to 2 of ING05 2.5 (registered, module digest, claim complete and what the registration says) |
| `versions` | the `brick-versions.lock` table; `check_versions` (table vs build) and `check_transition` (merge-base table vs head: a module-sha change without a `vN` bump fails) |

## Usage

```rust
use brick_kit::{Params, Registration, Registry, check_versions, render_versions};
use hw_proof::BrickKind;

// A builder's parameters, canonically (keys sorted, every parameter present).
let params = Params::new().int("width", 4).canonical().unwrap();
assert_eq!(params, "width=4");

// Its registration: kind, declared invariants, one module name per parameter set.
let mut registry = Registry::new();
registry
    .register(Registration::new("ripple-adder", 1, BrickKind::Comb).param_set(&params, "ripple_adder_w4"))
    .unwrap();

// The proofs program digests each module as a top and feeds the digests in.
let sha = format!("hnlf-sha256:{}", "ab".repeat(32));
let rows = registry.version_rows(&|_module| Some(sha.clone())).unwrap();
let table = render_versions(&rows).unwrap();      // committed as brick-versions.lock
assert!(table.starts_with("brick-versions 1\n"));
assert!(check_versions(&rows, &rows).is_ok());
```

A chip's `check` reads `bricks.lock` with `parse_lock`, then runs `check_lock(&lock, &registry,
&|module| module_digest(module), &[receipt_text, ...])`.  See the module docs of `check` for the
order of the steps and what each refuses.

## What it checks that a receipt cannot

A receipt can only say what its own rows say: a generator that dropped a reset row or an invariant
would produce a claim that looks complete.  The **registration** is the second source of truth:
`Registry::compare_claim` requires the claim's version, its `kind` and its invariants to be exactly
the declared ones.  The `kind` is also committed in the `claim-sha` preimage (K1b), so a pinned
citation commits to it.

## Quality gates

| gate | status |
|---|---|
| tests | unit, doc and integration tests; hostile corpora at every position of a lock line, a versions row and a `brick-claim` line; every prefix and byte-damage of a receipt, lock and table |
| coverage | at least 95 percent (`cargo tarpaulin --engine llvm`; BUILD enforces `--fail-under 95`) |
| lint | `cargo clippy --all-targets -- -D warnings`, `cargo doc` with `-D warnings` |
| purity | no capability, `#![forbid(unsafe_code)]`, `required_capabilities.json` empty, effect certificate re-verified in BUILD |
