### Fixed — the text substitution writes is bounded, and so is the expression nesting it builds (#22352)

The tree budget counted nodes, not what they carry. Binding copies a
value into every place a callee reads it, and pastes a bound expression
into every expression that reads it. The round-2 security review of
#22272 found two ways through:

- **Exponential text (HIGH, CWE-400/CWE-776-style).** Seven components,
  each passing its slot on as an expression that reads it ten times,
  built 152 MB (2.9 GB of memory) in a tree of seven nodes. One 100 KB
  string read by 100 leaves built 10 MB. Now:
  - `ResolveBudget::max_bytes` (default 8 MiB; EngramApp, the largest real
    app, writes 22 KB) bounds the text every mount writes: tags, part
    names, prop names and values, with a number counted as 8 bytes;
  - each mount is charged its callee's size before copying it, then the
    exact size of the copy, then each binding's growth before the grown
    value is built (`Growth`). An expression's new length is computed
    without building it. Nothing past the limit is allocated;
  - `BudgetLimit::Bytes` names the failure, with the mount chain.
- **Expression nesting (MEDIUM, CWE-674).** Each bound expression is
  pasted in brackets, and each link may add prefix `!`s, so a chain nests
  deeper at every link while staying small. The XAML emitter's recursive
  parser overflows a 1 MB stack between 800 and 1,600 levels. An
  expression substitution makes deeper may now nest at most
  `max(max_depth, its authored nesting)` levels (`expression_nesting`:
  brackets plus pending prefix operators, outside strings), or it is
  refused as a depth failure.
- **Cached components are shared, not cloned.** The cache holds
  `Arc<ResolvedComponent>`, so a lookup no longer copies the component; a
  mount copies its callee's layout only after the charge. This removes
  the copying half of #22353.

Tests: `tests/bytes.rs` (CWE-400, CWE-770, CWE-674) checks the charge at
its exact boundaries, measured from the output by an independent count;
each kind of bound value (number, escaped string, expression, `one-of`
keyword, dropped emit), the caller's part name, the callee charged before
its copy, and two mounts sharing one budget; the review's exponential
chain and fan-out on a 1 MB thread; and the nesting cap with brackets,
one and four prefix `!`s per link, brackets inside strings, and an
authored expression deeper than `max_depth` that must still resolve.

Mutants: 28 hand-written, one per check and count, 27 killed. The
survivor is equivalent: reporting an unbound expression as rewritten only
rebuilds the same text. The first run left nine alive, each a part of the
charge no test exercised; every test above that names one was added for it.

Not charged: the `-mN` suffix a repeat mount adds to its part names (a
few bytes per part, bounded by the node limit).
