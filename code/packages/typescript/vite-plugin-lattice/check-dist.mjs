/**
 * check-dist.mjs — did the Lattice compiler end up in a built app?
 *
 * Reading source cannot prove that a bundle is free of the compiler: an alias,
 * a re-export or a computed module name gets round any such scan.  The built
 * files cannot lie about it, so each app's BUILD looks at them after
 * `vite build`:
 *
 *     vite build  -->  dist/  -->  any compiler symbol?  -->  fail the BUILD
 *
 * The symbols below are strings of the compiler that survive minification.
 * `lattice_block` and `mixin_definition` are rules of the Lattice grammar.
 * `GrammarLexer` and `LexerError` come from the grammar-driven lexer the
 * compiler is built on, so an app that ships some other grammar lexer on
 * purpose would be reported too.
 *
 * This module is the only place the list lives.  It is plain JavaScript so that
 * every Node the repository uses can run it without a build step.  It does no
 * I/O: the files and the reporter are handed in (see check-dist-cli.mjs).
 */

export const COMPILER_SYMBOLS = Object.freeze([
  "GrammarLexer",
  "LexerError",
  "lattice_block",
  "mixin_definition",
]);

/**
 * Check a built output.
 *
 * @param {ReadonlyArray<{name: string, text: string}>} files every file of dist/
 * @param {{info(line: string): void, problem(line: string): void}} reporter
 * @returns {boolean} true only if there was a script to check and it was clean
 */
export function checkDist(files, reporter) {
  // A missing or half-written build must not read as a clean one.
  if (!files.some((file) => /\.[cm]?js$/.test(file.name))) {
    reporter.problem("check-dist: no JavaScript found; was the app built?");
    return false;
  }
  let clean = true;
  for (const { name, text } of files) {
    for (const symbol of COMPILER_SYMBOLS) {
      if (text.includes(symbol)) {
        reporter.problem(`check-dist: ${name} contains ${symbol}: the Lattice compiler is being shipped`);
        clean = false;
      }
    }
  }
  if (clean) reporter.info(`check-dist: ok (${files.length} files, no Lattice compiler)`);
  return clean;
}
