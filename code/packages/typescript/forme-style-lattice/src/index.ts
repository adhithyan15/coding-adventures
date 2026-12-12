/**
 * @coding-adventures/forme-style-lattice
 *
 * A pure transform from Lattice source text to CSS text (FM04 section 9.7).
 *
 *     { name, text }  --compileLatticeStyle(compiler)-->  { name, css }
 *
 * Where it sits
 * -------------
 * Forme's Style IR is the format-neutral description of styling shared by the
 * HTML, terminal and LaTeX backends.  Lattice is different: it is a CSS
 * superset (variables, mixins, control flow) that only makes sense for the
 * web.  So this package is an *opt-in web-theme path* beside the Style IR.  It
 * does not touch the kernel, it creates no StyleDocument, and nothing in the
 * core pipeline depends on it.
 *
 * Why the compiler is injected
 * ----------------------------
 * The function does not import a Lattice compiler.  It receives one through the
 * smallest contract it needs, `LatticeCompiler`.  That keeps this file pure
 * (no ambient authority, trivially testable with a fake) and lets the
 * application boundary decide which compiler to use.  The binding to the real
 * first-party compiler lives in `./transpiler.ts`.
 *
 * Why it never returns partial CSS
 * --------------------------------
 * A half-compiled stylesheet looks fine in a browser and silently drops rules.
 * So there are exactly two outcomes: a complete result, or a `LatticeStyleError`
 * that names the file, line and column.  A site build that sees the error must
 * fail.
 *
 * Determinism
 * -----------
 * The output is a function of (name, text, options) only.  Nothing here reads a
 * clock, the environment or a path, so two builds of one source are identical.
 */

/** The narrow contract this package needs from a Lattice compiler. */
export interface LatticeCompiler {
  /** Compile Lattice source to CSS text.  Throws on any error. */
  compile(text: string, options: { readonly minified: boolean }): string;
}

/** One Lattice source file, already read by a scoped adapter at the site. */
export interface LatticeSource {
  /** A stable, repository-relative name used in error messages (never an absolute path). */
  readonly name: string;
  readonly text: string;
}

export interface LatticeStyleOptions {
  /** Emit compact CSS.  Default false (readable output, easier to review). */
  readonly minified?: boolean;
}

export interface LatticeStyleResult {
  readonly name: string;
  readonly css: string;
}

/**
 * A compile failure with a location.  `line` and `column` are 1-based, or 0
 * when the compiler could not say where the problem was.
 */
export class LatticeStyleError extends Error {
  readonly file: string;
  readonly line: number;
  readonly column: number;
  readonly reason: string;

  constructor(file: string, line: number, column: number, reason: string) {
    super(`${file}:${line}:${column}: ${reason}`);
    this.name = "LatticeStyleError";
    this.file = file;
    this.line = line;
    this.column = column;
    this.reason = reason;
  }
}

/** A positive integer, or 0.  Anything else (undefined, NaN, negative) is "unknown". */
function position(value: unknown): number {
  return typeof value === "number" && Number.isInteger(value) && value > 0 ? value : 0;
}

/**
 * Pull a location out of whatever the compiler threw.  Lexer and transformer
 * errors carry `line`/`column`; parser errors carry them on a `token`.
 */
function locate(error: unknown): { line: number; column: number; reason: string } {
  if (typeof error !== "object" || error === null) {
    return { line: 0, column: 0, reason: String(error) };
  }
  const e = error as { message?: unknown; line?: unknown; column?: unknown; token?: { line?: unknown; column?: unknown } | null };
  const direct = position(e.line);
  const line = direct !== 0 ? direct : position(e.token?.line);
  const column = direct !== 0 ? position(e.column) : position(e.token?.column);
  const reason = typeof e.message === "string" ? e.message : String(error);
  return { line, column, reason };
}

/**
 * Compile one Lattice source to CSS.
 *
 * @throws {LatticeStyleError} if the compiler throws, or if the CSS could close
 *   an inline `<style>` element (the CSS is inlined into pages).
 */
export function compileLatticeStyle(
  compiler: LatticeCompiler,
  source: LatticeSource,
  options: LatticeStyleOptions = {},
): LatticeStyleResult {
  let css: string;
  try {
    css = compiler.compile(source.text, { minified: options.minified ?? false });
  } catch (error) {
    const { line, column, reason } = locate(error);
    throw new LatticeStyleError(source.name, line, column, reason);
  }
  if (typeof css !== "string") {
    throw new LatticeStyleError(source.name, 0, 0, "the compiler did not return CSS text");
  }
  if (/<\/style/i.test(css)) {
    throw new LatticeStyleError(source.name, 0, 0, "compiled CSS must not contain a closing style tag");
  }
  return { name: source.name, css };
}
