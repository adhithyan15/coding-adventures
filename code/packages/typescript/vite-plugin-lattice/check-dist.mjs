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
 * The markers below are strings that survive minification and belong to
 * Lattice alone, so an app that ships another grammar-based parser passes:
 *
 *     lattice_block, mixin_definition   rules of the Lattice grammar
 *     Undefined mixin '                 lattice-ast-to-css/src/errors.ts
 *     List index must be 1 or greater   lattice-ast-to-css/src/values.ts
 *
 * A test fails if the compiler's sources stop containing one of them.
 *
 * This module is the only place the list lives.  It is plain JavaScript so that
 * every Node the repository uses can run it without a build step.  It does no
 * I/O: the files and the reporter are handed in (see check-dist-cli.mjs).
 */

export const COMPILER_SYMBOLS = Object.freeze([
  "lattice_block",
  "mixin_definition",
  "Undefined mixin '",
  "List index must be 1 or greater",
]);

const USAGE = "usage: check-dist-cli.mjs <dist directory>";

/**
 * Turn the command-line argument into the one directory that may be read: a
 * real directory below the caller's working directory, reached without `..`
 * or a symlink.
 *
 * @param {string | undefined} argument what the caller typed
 * @param {string} cwd the caller's working directory
 * @param {{path: import("node:path").PlatformPath, isSymlink(path: string): boolean}} host
 * @returns {string} the absolute directory
 */
export function distDirectory(argument, cwd, { path, isSymlink }) {
  if (!argument) throw new Error(USAGE);
  if (argument.split(/[\\/]/).includes("..")) throw new Error(`refusing "..": ${argument}`);
  const target = path.resolve(cwd, argument);
  const inside = path.relative(cwd, target);
  const parts = inside.split(path.sep);
  // An empty result is the working directory itself; an absolute one is
  // another drive on Windows.
  if (!inside || parts[0] === ".." || path.isAbsolute(inside)) {
    throw new Error(`refusing a directory that is not below ${cwd}: ${argument}`);
  }
  let current = cwd;
  for (const part of parts) {
    current = path.join(current, part);
    if (isSymlink(current)) throw new Error(`refusing a symlink: ${current}`);
  }
  return target;
}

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
