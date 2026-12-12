# Twig refinement consequence kernel

The [Warrant source](../../../../../specs/twig-refinement-branch-consequence.warrant)
defines the obligation on one proposed fact for a conjunction's false branch.
For each environment: either the conjunction was true, or the proposed fact
must hold. A production consumer must quantify this over its admitted domain
for every fact it actually emits.

The existing checked Boolean source emitter generates the function in Rust,
Go, Python, TypeScript, C and C++. This is a working generated **finite semantic
kernel**, not a complete Twig implementation, production extractor binding or
general refinement-soundness proof. See [TW06](../../../../../specs/TW06-warrant-refinement-consequence-seed.md).

With the repository's pinned Rust toolchain, Go, Python, Node, C11/C++17 and an
already installed TypeScript 5.9.3 compiler:

```sh
python3 code/packages/rust/warrant-grammar/examples/twig-refinement/verify.py \
  --typescript-compiler /absolute/path/to/typescript/lib/tsc.js
```

No dependency is installed by this command. Missing tools, a different
TypeScript version, stale generated sources or a failed lane fail verification.
Use `--regenerate` only when intentionally updating the six generated snapshots;
`--receipt /absolute/path/receipt.json` retains tool, source and observed-output
identities. `--evidence-dir /absolute/path/new-directory` retains the actual
execution sources, emitted JavaScript and compiled binaries, including the
executed mutant and restored replay. Versions/entrypoints are recorded, not a
proof of the complete system toolchain. Cargo's configured target directory
is honored.

Every lane executes all eight Boolean triples and a separate 25-case witness
set: `x,y` in `{-2,-1,0,1,2}`, guard `(x < 1) and (y < 1)`, proposed false-arm
fact `x >= 1`. Six integer assignments refute the proposed fact. These finite
sets are the entire scope of the exhaustive execution claim; no dynamic value,
effectful/shadowed operator, unrestricted integer domain or source admission is
qualified. The oracle counts successful guard conditions independently of the
model's expression tree.

The verifier also compiles a mutated generated Rust function (conjunction
changed to disjunction), requires its successful execution to disagree with
the unchanged oracle, then restores and replays the original function. This is
a generated-kernel mutation, not a production Twig or Warrant-emitter mutant.

The next step is an actual source-bound production binding for guard/fact
extraction and independent predicate evaluation, coordinated with #20996 and
#20997. Larger language semantics, host-language implementations and reverse
proof/equivalence links remain separate milestones under #21125 and VER33.
