### Fixed — the composition budget's bypasses, found by its security review (#22272)

The first budget charged depth and nodes as the inlining walk *visited*
each output node. The review found work that happens without a visit:

- **Forwarding (HIGH, CWE-674/CWE-400).** A component whose root is a call
  site (`layout Card { Surface { Column { slot: children } } }`) is inlined
  in a loop at one node, each pass carrying everything built so far into
  the next as children. The node was charged once. 60 such links of 40
  columns carried 2,400 levels and overflowed a 1 MB stack; a wide variant
  built 307,000 nodes before any was counted. Now each substitution
  measures what it will splice: the callee's folded children plus the
  carried ones (`Shape`). It is refused if that cannot fit (`Spent::room`).
  The figures are lower bounds on the final subtree, so a refused subtree
  is never built.
- **Aliases (MEDIUM, CWE-674).** `layout A { B }` adds a component and no
  depth, and the binding walk recursed once per component: 700 aliases
  overflowed 1 MB in a debug build. `max_depth` now also bounds the mount
  chain (`Spent::chain`) in both walks. The inlining walk's chain can be
  longer than the binding walk's, because forwarded children are checked
  in the caller's scope but inlined one link deeper. So each walk checks
  its own chain.
- **Manifests re-read per mount (MEDIUM, CWE-400).** Each manifest is now
  read and parsed once per resolver (`manifests` cache, by path, failures
  included). 2,000 mounts of a 200 KB manifest: 657 ms → 4 ms (release).
- **Unbounded reads (CWE-400/CWE-835).** `read_bounded` reads at most
  `MAX_MANIFEST_BYTES` (256 KiB) of a manifest and `MAX_SOURCE_BYTES`
  (1 MiB) of a `.mil`/`.mll`. The largest real ones are 2.6 KB and 40 KB.
  It refuses anything that is not a regular file before opening it: a FIFO
  would block. A search that finds only an oversized manifest names that
  file instead of reporting the package missing.
- **Uncounted interface loads (MEDIUM, CWE-770).** Loading a component
  loads the interface of every component it mounts, before either walk
  counts them: 4,000 distinct mounts took 17 s. A layout that mounts more
  distinct components than `max_components` is now refused as it loads.
  The binding walk counts a loaded component's mounts at once, not on
  arrival. Otherwise each of 1,024 loads could load 1,024 interfaces
  before the count caught up: a million file reads. It also counts a
  component when it is *asked for*, so failed loads count too.
- **Budget errors from a load** carry the asking walk's full mount chain
  (`with_mount_chain`), and are fatal in the binding walk, never collected
  into `Multiple`.
- `CircularPackageReference` prints its cycle with the same bounded
  printer as `BudgetExceeded` (`print_chain`).

Tests:
- `tests/budget.rs`. The generator now writes forwarding components, aliases
  and wide components. The model expands the tree literally, and separates
  true graph cycles from a component re-entered through its children. The
  review's shapes and every limit are tested at their exact boundaries.
  400 random graphs run under random budgets.
- `tests/file_limits.rs`: both file limits at their exact boundaries, and a
  FIFO source.
- 23 mutants were run. 22 are killed, one of them only after adding
  `the_inlining_walk_holds_its_own_longer_chain_to_the_limit`. The
  survivor is equivalent: removing the metadata size pre-check leaves
  `take(max + 1)` bounding the read. Each of the two layers alone is
  enough. The manifest cache's effect is timed, not asserted.

Found along the way:
- #22348: a component nested inside itself through children is refused as
  a cycle, though it is finite. Pinned, not fixed.
- #22349: the layout parser overflows a 1 MB debug stack below its own
  nesting limit. Tests here stay under 63 levels per file.

