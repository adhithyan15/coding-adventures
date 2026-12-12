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

## Inventory and first pages

The [tracked inventory](INVENTORY.md) enumerates program roots, programming
grammar families, implementation ecosystems, curriculum tracks, Pages
destinations, and release workflow entry points. All 21 declared Pages URLs
returned HTTP 200 during this inventory pass. To refresh at a selected
revision:

```sh
revision=5773790dcfee8335fa6da05b90deffd1cdf257a3
python3 code/scripts/project_inventory.py "$revision" > code/specs/project-explainers/INVENTORY.md
```

Run the same command with `--include-packages` to inventory each tracked
package directory. Keep that expanded output separate from the portfolio
navigation. Start with a project. Link to the constituent packages from its
explainer.

- [Adj-Lang](adj-lang.md) has a runnable example, syntax notes, and an
  explicit distinction between reasoning replay and quote verification.
- [Venture Browser](venture.md) has a composition map, release instructions,
  and a specific host and artifact gap to close.

## Page queue

| Project | Existing entry point and evidence | Missing piece for the explainer |
|---|---|---|
| Lattice | [Live reference and playground](https://adhithyan15.github.io/coding-adventures/lattice/) | Use as the page model. Record which runtime and feature subset the playground exercises. |
| Warrant | [Source and assurance report](../../packages/rust/ct-compare/ASSURANCE.md) | Link the runnable source-generation example when its portfolio PR ships. Keep tested output distinct from reverse proof links. |
| Adj-Lang | [First page](adj-lang.md) | Add a redistributable pinned-source fixture that verifies both reasoning and quoted bytes. |
| Venture | [First page](venture.md) and [published prerelease](https://github.com/adhithyan15/coding-adventures/releases/tag/venture-v0.9.1) | Package one launchable shell with a checked capture. |
| CLI Builder | [JSON contract and implementation](../../programs/go/benchmark-tool/benchmark-tool.json) | Show one command shape and its generated help or error in two independent implementations. |
| Grammar tools | [Shared JSON grammar](../../grammars/json/) | Show one token and grammar change, generated artifacts, and successful parsing in two hosts. |
| Nib and Twig | [Nib browser lab](https://adhithyan15.github.io/coding-adventures/nib-web/) and [execution matrix](../LANG-PLATFORM-MATRIX.md) | Create one page per language. Pair an example with the exact interpreter, compiler, or backend cell that ran it. |
| Forme | [Live pipeline explainer](https://adhithyan15.github.io/coding-adventures/blog/2026-05-15-hello-forme.html) | Add a project entry focused on reproducible output, deployment ownership, and the difference between parser reuse and elapsed time. |
| Kiln | [Linux sandbox and recorder](../../programs/go/kiln/) | Add the supported-runner storyboard for a permitted read, an inaccessible host file, and a recorded checkout read. Track novel enforcement separately. |
| Trestle | [Public release](https://github.com/adhithyan15/coding-adventures/releases/tag/task-app-v0.5.12) | Walk one task through web and one native host. Separate downloadable, generated, and CI-only targets. |
| Engram and Journal | [Engram](https://adhithyan15.github.io/coding-adventures/engram/) and [Journal](https://adhithyan15.github.io/coding-adventures/journal/) | Verify a single create, persist, and reopen workflow on each supported live route. |
| Historical machines and circuits | [Computing-stack guide](../../learning/computer-architecture/computing-stack.md) | Group by layer, then give each live lab one repeatable trace or exercise. |
| Human-language curriculum | [Published book catalog](https://adhithyan15.github.io/coding-adventures/human-languages/books/) | Keep the existing educational URLs and connect each active track to its available book and practice entry points. |
