# mosaic-app-seam

The Serde-free seam between a Mosaic host and an app core: events come in and
slots go out as bounded JSON values (UI97 brick 27).

Contract: [`mosaic-app-seam.warrant`](mosaic-app-seam.warrant). Implementation:
[`mosaic-app-core`](../../../packages/rust/mosaic-app-core). Adapter to today's
runtime:
[`mosaic-app-core-adapter`](../../../packages/rust/mosaic-app-core-adapter).

## What is checked, and by what

| Check | By | Status |
|---|---|---|
| Parse and type-check (Warrant v1) | `warrant-grammar` `tests/v0_compat.rs` sweep | checked |
| Error names and order, the name rule over all 256 bytes, and the caps match the Rust crate | `mosaic-app-core` `tests/contract.rs` | checked |
| Round trip (decode of encode) | `mosaic-app-core` `tests/properties.rs` | tested, not proved |
| Hostile bytes: no panic, typed refusal, bounded allocation | `mosaic-app-core` `tests/fuzz.rs` | tested, not proved |
| `input` blocks compiled into a generated harness | none: no `evidence.bindings` yet | **not run** |

The UI95 brick W1 gate is for Mosaic *component* contracts and is not built yet,
so it does not apply here.
