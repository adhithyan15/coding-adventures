### Findings about dependencies (not fixed here)

- `NetSlice::range(msb, lsb)` returns MSB-first bits, contradicting the spec's
  `bits[i]` = pin bit `i`; this crate never uses it.
- `Netlist` uses `HashMap`s for modules and pin connections, so `to_json()` key
  order is not stable between processes; determinism checks compare through
  `serde_json::Value`.
- The JSON reader accepts a zero-width port (serde bypasses the `Port::new`
  assertion).
