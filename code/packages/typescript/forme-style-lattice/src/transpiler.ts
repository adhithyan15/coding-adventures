/**
 * Binds `LatticeCompiler` to the first-party `lattice-transpiler`.
 *
 * This is the one file that imports the real compiler, so the pure transform in
 * `./index.ts` stays free of it.  An application (a site's build stage) calls
 * `createTranspilerLatticeCompiler()` once at its boundary and injects the
 * result.  The transpiler's lexer, parser, emitter and precompiled grammar
 * modules are reused unchanged; nothing is copied or forked.
 */

import { transpileLattice } from "@coding-adventures/lattice-transpiler";
import type { LatticeCompiler } from "./index.ts";

export function createTranspilerLatticeCompiler(): LatticeCompiler {
  return {
    compile: (text, options) => transpileLattice(text, { minified: options.minified }),
  };
}
