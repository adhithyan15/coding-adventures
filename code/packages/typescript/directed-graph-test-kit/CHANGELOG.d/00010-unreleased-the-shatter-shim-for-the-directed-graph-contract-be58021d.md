## Unreleased - the shatter shim for the directed-graph contract

### Added

- A hand-written VER37 §5.8 shim for the directed-graph contract, the template a Warrant
  generator will reproduce. `shimSuite({ seed, test })` returns `shimTest(name, body)`,
  which registers one test running the body under 8 mandatory schedules (seeds from the test
  name alone) and 3 random ones (also from the suite seed), with `randomSchedules` and
  `replay` options.
- `kit.graph`, `kit.labeledGraph`: real graphs in frozen forwarding wrappers (composition,
  not subclassing). Results pass through untouched; every refusal becomes a fresh error of the
  same class, `code` and `codeName` with random `message` and `stack`, a seed-named
  string-keyed and symbol-keyed extra field, and random `toString`, `toJSON`,
  `Symbol.toPrimitive` and inspect output.
- `kit.toDot`, `kit.toMermaid`, `kit.toAsciiTable`: the package's renderers, given the
  real graph behind a wrapper, with refusals shattered.
- Step meters (graph options and the ASCII table's) shattered per schedule: as reported, split,
  inflated, or with an extra call; mixed per report in random schedules. Options reach the
  package through a Proxy stand-in, so each is still read once and only if it is the caller's own.
- `ShimFailure`: names the test, schedule, seed and meter mode, the thrown value (a contract
  error by its code), and a one-line replay.
- Self-check: property-based conformance against the plain package under every schedule, shatter
  coverage across seeds, sabotaged kits in `fixtures/negative/` (shattering off fails coverage;
  swapped codes fail conformance), consumer negative controls, and a per-file 95% coverage gate.
