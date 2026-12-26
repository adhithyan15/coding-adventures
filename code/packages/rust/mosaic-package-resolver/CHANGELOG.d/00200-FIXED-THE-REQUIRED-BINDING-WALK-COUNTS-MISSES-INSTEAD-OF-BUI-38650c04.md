### Fixed — the required-binding walk counts misses instead of building them (#22372)

At each call site the binding walk scanned every slot of the callee. For
each missing required slot it built a full `SlotBindingMissing`, cloning
strings and joining the whole call-site path, and only then discarded it
if the report was already at `MAX_REPORTED_ERRORS`. A component with
38,000 required slots mounted 5,000 times built 190 million errors in
67 s (HIGH, CWE-400/CWE-1050).

- `ResolvedComponent` keeps `required`: the names of the slots a call
  site must bind (no default, not the child-mount slot). It replaces the
  `child_mount` field, which only that check read. A call site counts the
  props that name one, so finding how many slots are missing costs
  O(props).
- `report_missing` builds errors only while the report has room: at most
  that many per call site, in declaration order, with the path joined
  once. The rest go to `omitted`. `check_declared` likewise counts an
  `UndeclaredPackageReference` past the cap without building it, or
  reading the package's manifest for its version.
- The report is unchanged: the same errors, in the same order, with the
  same `omitted` count.

The walk visits each layout once, so its visits are linear in what it has
read. The total read is not yet capped (#22377). Charging visits to
`max_nodes` was tried and dropped: a forwarding alias is two visits but
one output node, so it refused output that fits, and four budget tests
caught it.

Tests: `tests/binding_walk.rs` (8):
- the report against an independent model, around and across the cap;
- the camelCase spelling and an unknown prop bind nothing;
- the child-mount slot is not required;
- 40 million misses against one call site's worth (before: 13.0 s against
  1.7 s);
- a layout of 20,000 call sites with 1,000 slots against 1 slot (before:
  9.2 s against 0.4 s);
- 400,000 misses on 720 KB call-site paths against short ones (before:
  7.8 s against 0.9 s);
- an undeclared package past the cap is counted.

Mutants: 14, 13 killed. The long-path test was added because the
"room ignores how full the report is" mutant survived the first run.
Equivalent: an `UndeclaredPackageReference` built past the cap. It is
built at most once per (manifest, package) pair, and the manifest read
behind it is cached, so the cost does not change with the input.
