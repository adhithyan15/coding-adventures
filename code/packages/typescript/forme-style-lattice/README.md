# @coding-adventures/forme-style-lattice

A pure transform from **Lattice source text to CSS text** for Forme web themes.
Implements [FM04 section 9.7](../../../specs/FM04-forme-style-ir.md).

Lattice ([spec 17](../../../specs/17-lattice-transpiler.md)) is a CSS superset
with variables, mixins and control flow. This package lets a Forme site author
part of its stylesheet in Lattice and compile it at build time. It is an
opt-in **web-theme path** beside the format-neutral Style IR: the HTML, terminal
and LaTeX backends are unchanged, and nothing in the Forme core depends on it.

## How it fits

```
site stage (scoped read adapter)  ->  { name, text }
        compileLatticeStyle(compiler, source)        <- this package, pure
site stage (inline / emit asset)  <-  { name, css }
```

- The compiler is injected through the narrow `LatticeCompiler` interface.
  `src/transpiler.ts` binds it to the first-party `lattice-transpiler`
  (reusing its lexer, parser, emitter and precompiled grammar).
- No filesystem, network, clock or environment access
  (`required_capabilities.json` is empty). Reading `.lattice` files and storing
  the CSS belong to the site's scoped adapters.
- A compile error throws `LatticeStyleError` (`file`, `line`, `column`); partial
  CSS is never returned.
- Output depends only on the name, text and options, so builds are deterministic.

## Usage

```ts
import { compileLatticeStyle } from "@coding-adventures/forme-style-lattice";
import { createTranspilerLatticeCompiler } from "@coding-adventures/forme-style-lattice/src/transpiler.ts";

const { css } = compileLatticeStyle(
  createTranspilerLatticeCompiler(),
  { name: "tokens.lattice", text: "$c: #a82c10; a { color: $c; }" },
);
// "a {\n  color: #a82c10;\n}\n"
```

Tests: `npm test` (coverage gate 95%).
