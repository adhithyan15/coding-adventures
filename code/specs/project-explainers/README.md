# Project and language explainers

Coding Adventures can be explored by the artifact a reader wants to inspect.

| Group | What belongs here | Examples |
|---|---|---|
| Language workbenches | A syntax, frontend, transpiler, compiler, or execution model | Lattice, Nib, Twig, Warrant, Adj-Lang, BASIC, ALGOL |
| Reusable components | A small contract with multiple consumers or implementations | CLI Builder, grammar tools, IRs, document AST, paint instructions |
| Systems and applications | A product assembled from several components | Venture, Trestle, Engram, Journal, VisiCalc, processor labs |
| Build and assurance | Evidence collection, build reproducibility, and publication boundaries | Go build tool, Kiln, Warrant assurance, Forme deployment |
| Learning and experiments | A curriculum track, interactive lesson, benchmark, or historical reproduction | Language Ladder, books, ENIAC, ARM1, ML Learning Lab |

Groups describe a project’s purpose. An entry can belong to more than one.
Give readiness a separate field. Use **released**, **live**, **locally
reproduced**, **source evidence**, **planned**, or **unreviewed**, and name
the exact surface the label applies to. A grammar, BUILD file, workflow, or
test directory establishes a repository location. A release URL, CI run,
or fresh local result establishes a specific observed outcome.

## Explainer format

[Lattice](https://adhithyan15.github.io/coding-adventures/lattice/) offers a
short purpose statement, an example, an interactive playground, a syntax
reference, and a pass-by-pass architecture view. Its
[page composition](../../programs/typescript/lattice-docs/src/App.tsx) is the
model for the reading order. A CLI or native application can use a terminal
or visual fixture in the same slot.

1. Write a one-sentence description and link the source.
2. Put a small runnable example or live playground before the architecture.
   Include the expected output and a version or revision a reader can pin.
3. Explain the pipeline in input-to-output order. Link the components and
   identify where they are reused.
4. Provide a compact reference for the syntax, API, or controls used in the
   example.
5. Show the evidence and unfinished work together. Name the current boundary
   and describe the smallest next deliverable.
6. Keep the explanation accessible as text. Add interactivity when it
   demonstrates behavior and keep a static route to the same information.

An explainer is ready to feature once the linked demo works on a stated
configuration, the public evidence supports its claims, and known gaps are
visible on the page. Existing deployments and curriculum routes keep
their identities.
