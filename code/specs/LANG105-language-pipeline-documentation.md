# LANG105 — Language pipeline documentation

## Purpose

Give readers a source-backed map of the execution and translation pipelines
before adding the detailed IIR guide and individual language pages. This is the
first documentation slice of issue #21029, under the delivery program #21028.
Twig's signature experiment remains refinement types; its checking boundaries
must be explained at the actual entrypoints.

## Initial delivery

Publish a `compiler-paths` documentation page under the existing Language
Platform product, using the Products Markdown reader and navigation. The page
must identify the inspected source revision and distinguish source inspection
from fresh runtime observations and retained historical results.

Cover these paths with links to their implementation:

1. Twig source through its concrete syntax tree, optional type-check gate and
   `twig-ir-compiler` into `interpreter_ir::IIRModule`.
2. Dartmouth BASIC and Brainfuck through their direct IIR frontends and
   `lang-aot` dispatch, including Brainfuck's additional AOT adaptation.
3. IIR execution through the VM, JIT and selected AOT/backend entrypoints as
   separate routes, rather than a universal serial VM-to-JIT-to-AOT chain.
4. Twig's typed AST through `twig-to-semantic-ir`, Semantic IR validation and a
   source-emitting backend. Explain what the convenience API actually checks.
5. The distinct historical BASIC `compiler_ir`/GE-225 route and older Python
   SIR00 design, without presenting them as interchangeable with IIR or SIR10+.

The initial page is an architecture map. It does not introduce a compiler
adapter, change language semantics, or claim to replay the backend matrix.
Later executable walkthroughs and reference chapters have their own issues.

## Evidence and claim rules

- Every diagram arrow names an implemented caller or API. Backend availability
  is qualified by operations, representation, runtime and tested source cohort.
- Link source examples to existing tests, but label a test read from source as
  such until it has actually been run. Historical LANG94 results retain their
  source pin and do not qualify current main.
- Parsing an annotation, carrying a type hint, structural IR validation and
  refinement proof are different operations. Audit each public Twig path;
  do not transfer one entrypoint's guarantees to another.
- A proposed Semantic IR-to-IIR connection is a gap unless an implemented
  adapter is identified. Rust SIR10+ and older Python SIR00 are distinct designs.
- Use canonical specs and package documentation as references. Keep mutable
  delivery status in GitHub issues, outside the published architecture table.

## Validation and publication

Check every local source link and docs heading against the declared revision.
Run the relevant Products tests, TypeScript check and clean build/verification;
inspect the generated docs route, index, navigation and internal links. Follow
repository exact-head independent security review and PR/CI requirements.
Verify the merged payload and actual published docs route before calling the
page live. No compiler-runtime tests are required for a purely documentary
map, and no compiler execution result may be inferred from site checks.
