// generators.ts — seeded generators for doc-shard's property and fuzz tests.
//
// REPO01 1b asks for property tests "over generated documents" and fuzzing of
// the parser and of the heading-to-file-name function. Both need inputs that
// are (a) varied enough to find what a hand-written example misses and
// (b) reproducible, so a failure can be replayed. A seeded generator gives
// both: the seed is printed with every failure, and the same seed always
// builds the same document.
//
// Why not `Math.random`? The library takes no ambient randomness (CLAUDE.md
// rule 17), and its tests should not either: a failure that cannot be
// replayed is a failure nobody can fix. The generator is a 32-bit xorshift,
// which is far from cryptographic and does not need to be. It only has to
// visit many shapes of input, deterministically.
//
// What a generated document is made of
// ------------------------------------
//
// A document is a sequence of BLOCKS joined by line endings. Each block is
// one of the shapes the 1b list names:
//
//   | block                | why it is interesting                          |
//   |----------------------|------------------------------------------------|
//   | heading at level 1-6 | only the plan's level may split                |
//   | fenced code with `#` | a `## x` inside ``` or ~~~ is not a heading    |
//   | indented code        | four spaces, then `## x`: still not a heading  |
//   | front matter         | `---` blocks at the very top                   |
//   | bullet / table row   | the two non-heading entry shapes               |
//   | prose                | combining marks, right-to-left, wide, emoji    |
//   | empty                | an empty section between two headings          |
//
// and the document as a whole may use LF, CRLF or a mix, start with a byte
// order mark, carry trailing whitespace, and lack a final newline.

/** A deterministic 32-bit xorshift generator. Never returns the same stream for two seeds. */
export class Rng {
  #state: number;

  constructor(seed: number) {
    // xorshift has one fixed point, zero, from which it never leaves. Fold the
    // seed so that zero (and any seed) becomes a non-zero starting state.
    this.#state = (seed ^ 0x9e3779b9) >>> 0 || 0x6d2b79f5;
  }

  /** The next unsigned 32-bit value. */
  next(): number {
    let x = this.#state;
    x ^= x << 13;
    x >>>= 0;
    x ^= x >>> 17;
    x ^= x << 5;
    x >>>= 0;
    this.#state = x;
    return x;
  }

  /** An integer in [0, n). */
  below(n: number): number {
    return this.next() % n;
  }

  /** True with probability 1/n. */
  oneIn(n: number): boolean {
    return this.below(n) === 0;
  }

  /** One element of a non-empty list. */
  pick<T>(items: readonly T[]): T {
    return items[this.below(items.length)];
  }
}

/**
 * Text fragments chosen to stress a slug and a splitter.
 *
 * Each row names what it tests. The Windows device names and path pieces are
 * here because a heading is the ONLY input that reaches a file name, so a
 * heading is where an attacker would put them.
 */
export const FRAGMENTS: readonly string[] = [
  "Added", "Fixed", "Changed", "Removed", "1.2.3", "2026-12-26",
  "CON", "nul", "Com1", "LPT9", "aux.txt", "PRN.", // Windows device names
  "..", "../..", "./", "/etc/passwd", "C:\\Windows", "a\\b", "x/y", // path pieces
  "\u0000", "\u0007", "\u001b[31m", "\u007f", "\u0085", "\u2028", // controls
  "e\u0301", "\u0915\u094d\u0937", "a\u20dd", // combining marks, a Devanagari conjunct
  "\u05e9\u05dc\u05d5\u05dd", "\u0645\u0631\u062d\u0628\u0627", "\u202e", "\u200f", // right-to-left, overrides
  "\u4e2d\u6587", "\u30ab\u30bf\u30ab\u30ca", "\uff21\uff22", "\u{1f600}", "\u{1f468}\u200d\u{1f469}", // wide, emoji
  "\ud800", "\udfff", // lone surrogates
  "\u00a0", "\u3000", "\t", "  ", // spaces that are not U+0020
  "#", "##", "###", "-", "|", "`", "```", "~~~", "*", "_", // the splitter's own syntax
  "Tamil \u0bb0", "Tamil \u0ba4", // two headings that fold to one slug
  "x".repeat(120), "\u00e9".repeat(80), // longer than the slug cap
];

/** A short line of text built from fragments and plain words. */
export function textLine(rng: Rng, maxParts = 5): string {
  const parts: string[] = [];
  const count = 1 + rng.below(maxParts);
  for (let i = 0; i < count; i += 1) {
    parts.push(rng.oneIn(3) ? rng.pick(FRAGMENTS) : rng.pick(["note", "entry", "release", "word", "A", "b"]));
  }
  return parts.join(rng.oneIn(4) ? "" : " ");
}

/** A heading's text, as an attacker or a careless author might write one. */
export function headingText(rng: Rng): string {
  return textLine(rng, 6);
}

/** The shapes a document can be split on, as `DocShardPlan` names them. */
export type GeneratedShape = 2 | 3 | "bullet" | "table-row";

/** One block of a generated document, as lines without their endings. */
function block(rng: Rng, shape: GeneratedShape, first: boolean): string[] {
  const kind = rng.below(10);
  switch (kind) {
    case 0: {
      // A heading at any level, so levels other than the plan's are present.
      const level = 1 + rng.below(6);
      return [`${"#".repeat(level)} ${headingText(rng)}`];
    }
    case 1: {
      // A fenced block whose body looks like every entry shape.
      const fence = rng.pick(["```", "~~~", "````", "   ```"]);
      const body = ["## inside a fence", "### also inside", "- a bullet inside", "| 1 | row inside |", textLine(rng)];
      // Sometimes the fence is never closed, which must make the splitter treat
      // the rest of the document as code rather than cut it in half.
      return rng.oneIn(6) ? [fence, ...body] : [fence, ...body, fence.trim().slice(0, 3)];
    }
    case 2:
      // Indented code: four spaces is not an ATX heading or a column-0 bullet.
      return ["    ## indented, not a heading", "    - indented, not an entry"];
    case 3:
      return first ? ["---", `title: ${textLine(rng)}`, "---"] : ["---"];
    case 4:
      return [""]; // an empty line, so empty sections occur
    default:
      // The entry shape this plan splits on, so most documents have entries.
      return [entry(rng, shape)];
  }
}

/** One entry-start line of the given shape. */
export function entry(rng: Rng, shape: GeneratedShape): string {
  if (shape === "bullet") return `- ${headingText(rng)}`;
  if (shape === "table-row") return `| ${rng.below(400)}${rng.oneIn(3) ? "\u2013" + rng.below(400) : ""} | ${headingText(rng)} |`;
  return `${"#".repeat(shape)} ${headingText(rng)}`;
}

/** A whole generated document, with its line-ending choices applied. */
export function generatedDocument(rng: Rng, shape: GeneratedShape): string {
  const lines: string[] = [];
  if (rng.oneIn(3)) lines.push(`# ${headingText(rng)}`, "");
  const blocks = rng.below(24);
  for (let i = 0; i < blocks; i += 1) {
    for (const line of block(rng, shape, i === 0)) {
      // Trailing whitespace on some lines, including on entry-start lines.
      lines.push(rng.oneIn(8) ? `${line}${rng.pick([" ", "  ", "\t", " \u00a0"])}` : line);
    }
    if (rng.oneIn(2)) lines.push(textLine(rng));
  }
  // Line endings: LF, CRLF, or a per-line mix.
  const style = rng.below(3);
  let text = "";
  lines.forEach((line, index) => {
    const ending = style === 0 ? "\n" : style === 1 ? "\r\n" : rng.pick(["\n", "\r\n"]);
    text += index + 1 < lines.length ? line + ending : line;
  });
  if (lines.length > 0 && !rng.oneIn(4)) text += style === 1 ? "\r\n" : "\n"; // usually a final newline
  if (rng.oneIn(10)) text = `\ufeff${text}`; // a byte order mark
  return text;
}

/** A string of arbitrary UTF-16 code units, lone surrogates and NUL included. */
export function arbitraryText(rng: Rng, maxLength: number): string {
  const length = rng.below(maxLength + 1);
  let out = "";
  for (let i = 0; i < length; i += 1) {
    const choice = rng.below(8);
    if (choice < 3) out += rng.pick(["#", "#", " ", "\n", "\r", "-", "|", "`", "~", "1"]);
    else if (choice < 5) out += String.fromCharCode(0x20 + rng.below(0x5f));
    else if (choice < 7) out += String.fromCharCode(rng.below(0x10000));
    else out += rng.pick(FRAGMENTS);
  }
  return out;
}
