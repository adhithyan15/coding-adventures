# 0.1.2: records and tuples (VER04y slice 5, #21620)

- The lowering value is a tree, one backend value per leaf. Construction, projection and
  `set<f>(r, e)` are wiring; `==`, `!=` and `if` work leaf by leaf; `match` on an
  aggregate stays `W0812`.
- Flatten layout: declaration order, depth first, first field lowest. Ports are
  `<param>.<path>` and, for an aggregate result, `result.<path>`; `Port` gains `offset`.
- Shapes are memoised and bounded (depth 4, 1024 leaf bits, 256-byte paths) before any
  layout or circuit is built. A breach is `W0812` naming the parameter and field.
- New `lower_flat` (one value per leaf in, one per result leaf out). `lower` now returns
  an error for a result with more than one leaf.
- **API change:** `BlastLimits::max_input_bits` is `Option<u32>` (`None` is the profile
  default: 64 hardware, 256 machine) and `validate` takes the `Profile`; the ceiling is
  160 or 512 accordingly.
- Differential: aggregate models for every form of VER04y 3.6 against the evaluator on
  both backends, plus six aggregate source mutants; the hostile mutation fuzz corpus now
  includes them.
