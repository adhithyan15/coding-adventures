import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { packageRoot, listFiles } from "./gitexec-fixtures.js";

// -- 2. Ratchet --------------------------------------------------------------

const LAUNCHERS = new Set(["gitexec.ts", "executor.ts"]);
// Modules whose exports start programs or run code in another process.
const LAUNCH_MODULES = new Set([
  "child_process", "node:child_process", "worker_threads", "node:worker_threads",
  "cluster", "node:cluster", "vm", "node:vm", "inspector", "node:inspector",
]);
// The only modules src/ and scripts/ may load, besides relative paths. An
// allowlist, not a denylist: Node keeps adding builtins that run code or
// start processes (repl, inspector/promises, test runners), and a new one
// must be reviewed here before it can be imported.
const ALLOWED_SPECIFIERS = new Set([
  "node:crypto", "node:fs", "node:module", "node:os", "node:path", "node:url", "node:util",
  "@coding-adventures/starlark-interpreter",
]);
/**
 * Whether `name`, loaded from `fromFile`, is allowed: a listed module, or a
 * relative path whose target (after symlinks) stays under src/ or
 * scripts/. `../../node_modules/x` or a file elsewhere in the package would
 * load code the ratchet never reads.
 */
function allowedSpecifier(name: string, fromFile: string): boolean {
  if (ALLOWED_SPECIFIERS.has(name)) return true;
  if (!name.startsWith("./") && !name.startsWith("../")) return false;
  // Node reads a relative specifier as a URL: a query or fragment
  // (`./executor.js?fresh`) loads the file under another name, `%75` is a
  // `u` and `%2e%2e` a `..`, and `\` is a separator. None is needed, and
  // each lets a spelling the rules read one way load another file.
  if (/[?#%\\]/.test(name)) return false;
  return insideScannedRoots(nodeResolved(name, fromFile));
}

/** The file Node loads for relative specifier `name` from `fromFile`. */
function nodeResolved(name: string, fromFile: string): string {
  return fileURLToPath(new URL(name, pathToFileURL(fromFile)));
}

/**
 * Whether relative specifier `name`, loaded from `fromFile`, is executor.ts
 * by identity: resolved, `.js` read as the `.ts` beside it, and compared
 * after symlinks. `../src/executor.js` and `./x/../executor.js` are
 * executor too, whatever the spelling.
 */
function isExecutor(name: string, fromFile: string): boolean {
  if (!name.startsWith("./") && !name.startsWith("../")) return false;
  const real = (file: string) => {
    try {
      return fs.realpathSync.native(file);
    } catch {
      return path.resolve(file);
    }
  };
  let target: string;
  try {
    target = nodeResolved(name.replace(/[?#].*$/s, ""), fromFile);
  } catch {
    return true; // Node cannot read it as a path either; treat it as executor.
  }
  const executor = real(path.join(packageRoot, "src", "executor.ts"));
  return [target, target.replace(/\.([cm]?)js$/, ".$1ts"), `${target}.ts`]
    .some((candidate) => real(candidate) === executor);
}

function insideScannedRoots(target: string): boolean {
  const real = (file: string) => {
    try {
      return fs.realpathSync.native(file);
    } catch {
      return file; // A target that does not exist yet (x.js for x.ts).
    }
  };
  // A missing file may sit under a symlinked directory: resolve the
  // nearest existing ancestor and keep the rest of the path.
  let existing = target;
  while (!fs.existsSync(existing) && path.dirname(existing) !== existing) {
    existing = path.dirname(existing);
  }
  const resolved = path.join(real(existing), path.relative(existing, target));
  return ["src", "scripts"].some((dir) => {
    const relative = path.relative(real(path.join(packageRoot, dir)), resolved);
    return relative !== "" && !relative.startsWith("..") && !path.isAbsolute(relative);
  });
}

// Ambient objects whose every use is a hit, allowed only on exactly listed
// lines (TOKEN_ALLOWED, RAW_ALLOWED). Recognising "safe" shapes failed
// twice: Node adds launching members (process.execve), and JavaScript has
// more assignment targets than a rule can list (`(process.env.PATH) = x`,
// `process.env.PATH! = x`, destructuring and for-of targets). An exact line
// allowlist makes every new use a reviewed change, whatever its syntax.
const AMBIENT_NAMES = new Set(["process", "global", "Reflect"]);
// Keys that reach the Function constructor or rewrite objects; as string
// literals (`f["constructor"]`) they are hits like the names below.
const REFLECTIVE_KEYS = new Set(["constructor", "prototype", "__proto__"]);
// Reflection that enumerates an object's own keys finds the Function
// constructor without naming it (security review round 6).
const ENUMERATING_NAMES = new Set([
  "getOwnPropertyNames", "getOwnPropertyDescriptors", "getOwnPropertySymbols", "setPrototypeOf",
  "ownKeys",
]);
// Names that reach a program or code by another road.
const LAUNCH_NAMES = new Set([
  "eval", "Function", "binding", "_linkedBinding", "dlopen", "getBuiltinModule", "execve",
  "Bun", "Deno",
]);

/**
 * Line numbers where TypeScript or JavaScript source could start a program:
 *
 * ```
 * "child_process" anywhere as a string     a launching module (also
 *   (import/export ... from, require,      worker_threads, cluster)
 *   import x = require)
 * import(x)                                x not a plain string
 * require or req, in any shape but         req is any name declared by
 *   `req("plain string")`                  `const req = createRequire(...)`;
 *                                          `(req)(x)`, `req?.(x)` and
 *                                          `const r = req` are all hits
 * createRequire in any other shape         a loader the ratchet cannot follow
 * eval, Function, process.binding,         code or a program by
 * process.dlopen, getBuiltinModule,        another road (vm and inspector
 * Bun, Deno                                are launching modules too)
 * "git", `git`                             git named as a whole string
 * ```
 *
 * The rules run over tokens, not text, so a word in a comment or a message
 * is not a hit, and `RegExp#exec` is not mistaken for child_process.exec.
 * The lexer is written here rather than taken from a parser package: the
 * repository admits a new npm dependency only after review, and TypeScript 7
 * ships no parser API.
 *
 * A lexer without a parser has one hard question: is a `/` a regex literal
 * or division? A wrong guess opens a phantom string at the next quote and
 * hides code. So `/` is a regex only where an expression must start.
 * Postfix and prefix `++`/`--`/`!` (a line break makes them prefix), a
 * keyword used as a property (`stats.in`, `q.for(1)`) and the `)` of
 * `if`/`while`/`for`/`with` are told apart. The lexer throws (and the test
 * fails) in the places it knows it cannot decide: `/` after a `}`, after
 * the contextual words `of`, `let`, `yield` and `await`, and at the start
 * of a line after an operand (where a semicolon may be inserted). It also
 * throws on an unterminated string, comment, template or regex, and on an
 * identifier spelled with escapes such as `\u0065val`.
 *
 * These rules are heuristics, so they are not the guarantee. The guarantee
 * is a second check that uses no lexer (`RAW_LAUNCH_TEXT` below): it reads
 * raw lines, flags launch words, escapes and every indirect road to a
 * loader, and compares them with an exact allowlist. Whatever a misread `/`
 * hides from the token rules is still raw text.
 *
 * Modules load only from an allowlist (`ALLOWED_SPECIFIERS`), checked both
 * on tokens and on raw text, so a builtin that runs code (repl,
 * inspector/promises, the test runner) cannot be imported unreviewed. A
 * relative path must resolve (through symlinks) under src/ or scripts/, so
 * `../../node_modules/...` cannot load code the ratchet never reads.
 * `process`, `global` and `Reflect` are hits wherever they appear, and so
 * is importing executor.ts (which runs arbitrary shell commands): the few
 * uses the tree needs are listed line by line in TOKEN_ALLOWED and
 * RAW_ALLOWED, so every new one is a reviewed change, whatever its syntax.
 *
 * Known gap: a property key computed in another statement
 * (`const k = "constr" + "uctor"; f[k](code)`) reaches the Function
 * constructor, or anything else, and no text rule can see it. A static
 * check is cumulative friction, not a proof; a runtime layer (running the
 * non-launcher tests under Node's permission model without child-process
 * or worker access) is the independent check for that class.
 */
type Token =
  | { kind: "name"; text: string; line: number }
  /**
   * `afterCondition` marks the `)` that closes `if (...)`, `while (...)`,
   * `for (...)` or `with (...)`: a statement, not an operand, follows it.
   */
  | { kind: "punct"; text: string; line: number; afterCondition?: boolean }
  /** A quoted string, or a template with no `${}`; `value` is cooked. */
  | { kind: "string"; value: string; line: number }
  /** A template with at least one `${}`. */
  | { kind: "template"; line: number }
  | { kind: "number"; line: number }
  | { kind: "regex"; line: number };
// Every token also records `end`, the line it ends on, so a line break
// between two tokens can be seen (it changes what `/`, `++` and `!` mean).
type Placed = Token & { end?: number };

// After these words an expression starts, so `/` opens a regex literal.
const KEYWORDS_BEFORE_EXPRESSION = new Set([
  "return", "typeof", "instanceof", "in", "new", "delete", "void", "throw",
  "case", "do", "else", "default", "extends",
]);
// Words that are keywords in some places and plain names in others: the
// lexer cannot tell which, so a `/` after one is refused.
const CONTEXTUAL_WORDS = new Set(["of", "let", "yield", "await"]);
const CONDITION_WORDS = new Set(["if", "while", "for", "with"]);

/**
 * Whether the token at k ends an operand (so a following `/` divides):
 * true, false (an expression starts: `/` opens a regex), or "unknown".
 */
function endsOperand(tokens: Placed[], k: number): boolean | "unknown" {
  const t = tokens[k];
  if (t === undefined) return false;
  const before = tokens[k - 1];
  switch (t.kind) {
    case "name":
      // A property name (`stats.in`, `this.#of`) is an operand whatever it spells.
      if (before?.kind === "punct" && (before.text === "." || before.text === "#")) return true;
      if (KEYWORDS_BEFORE_EXPRESSION.has(t.text)) return false;
      if (CONTEXTUAL_WORDS.has(t.text)) return "unknown";
      return true;
    case "number":
    case "string":
    case "regex":
      return true;
    case "template":
      return false;
    case "punct":
      switch (t.text) {
        case ")":
          return !t.afterCondition;
        case "]":
        case "`":
          return true;
        case "}":
          return "unknown";
        // Postfix after an operand (`n++`, `total!`), prefix otherwise. A
        // line break before `++`/`--` makes them prefix (a restricted
        // production), and TypeScript reads no non-null `!` across one.
        case "++":
        case "--":
        case "!": {
          const newlineBefore = before !== undefined && t.line > (before.end ?? before.line);
          return newlineBefore ? false : endsOperand(tokens, k - 1);
        }
        default:
          return false;
      }
  }
}
const NAME = /[\p{ID_Start}$_][\p{ID_Continue}$\u200c\u200d]*/uy;
const NUMBER =
  /(?:0[xXoObB][\da-fA-F_]+n?|(?:\d[\d_]*\.?[\d_]*|\.\d[\d_]*)(?:[eE][+-]?\d[\d_]*)?n?)/y;

function tokenize(source: string): Token[] {
  const tokens: Placed[] = [];
  // Called once a token's text is consumed, so `line` is its last line.
  const emit = (t: Token): void => {
    tokens.push({ ...t, end: line });
  };
  let i = 0;
  let line = 1;
  // Brace depth in code, and the depth at which each open `${` began.
  let depth = 0;
  const templates: number[] = [];
  const fail = (why: string): never => {
    throw new Error(`ratchet lexer: ${why} at line ${line}`);
  };
  // JavaScript ends a line at \n, \r (alone or before \n), U+2028, U+2029.
  const newlineAt = (k: number): boolean => {
    const c = source[k];
    return c === "\n" || (c === "\r" && source[k + 1] !== "\n") || c === "\u2028" || c === "\u2029";
  };
  const regexAllowed = (): boolean => {
    const ends = endsOperand(tokens, tokens.length - 1);
    if (ends === "unknown") fail("cannot tell a regex from division");
    // After an operand and a line break, `/` divides unless JavaScript
    // inserts a semicolon there, which turns on what came before (a
    // declaration with no initializer, a type alias, an import, `break`).
    // The lexer cannot follow those rules, so it refuses.
    const prev = tokens[tokens.length - 1];
    if (ends === true && prev !== undefined && line > (prev.end ?? prev.line)) {
      fail("a line that starts with / after an operand");
    }
    return ends === false;
  };
  // For each open "(", the token before it, to recognise `if (...)`.
  const parens: Array<Token | undefined> = [];
  // Reads one escape after a backslash at i; returns the cooked text.
  const escape = (): string => {
    const c = source[i + 1];
    if (c === undefined) fail("unterminated escape");
    const simple: Record<string, string> = {
      n: "\n", t: "\t", r: "\r", b: "\b", f: "\f", v: "\v", "0": "\0",
    };
    if (c === "x") {
      const hex = source.slice(i + 2, i + 4);
      if (!/^[\da-fA-F]{2}$/.test(hex)) fail("bad \\x escape");
      i += 4;
      return String.fromCodePoint(parseInt(hex, 16));
    }
    if (c === "u") {
      const braced = /^\{([\da-fA-F]{1,6})\}/.exec(source.slice(i + 2, i + 10));
      if (braced) {
        i += 2 + braced[0].length;
        return String.fromCodePoint(parseInt(braced[1], 16));
      }
      const hex = source.slice(i + 2, i + 6);
      if (!/^[\da-fA-F]{4}$/.test(hex)) fail("bad \\u escape");
      i += 6;
      return String.fromCharCode(parseInt(hex, 16));
    }
    if (newlineAt(i + 1) || c === "\r") {
      // A line continuation: the escaped line break is dropped.
      i += source.startsWith("\r\n", i + 1) ? 3 : 2;
      line += 1;
      return "";
    }
    i += 2;
    return simple[c] ?? c;
  };
  // Reads template text from i up to "`" (end) or "${" (an expression).
  const templateChunk = (): { value: string; ended: boolean } => {
    let value = "";
    for (;;) {
      const c = source[i];
      if (c === undefined) fail("unterminated template");
      if (c === "`") {
        i += 1;
        return { value, ended: true };
      }
      if (c === "$" && source[i + 1] === "{") {
        i += 2;
        return { value, ended: false };
      }
      if (c === "\\") {
        value += escape();
        continue;
      }
      if (newlineAt(i)) line += 1;
      value += c;
      i += 1;
    }
  };

  if (source.startsWith("#!")) {
    while (i < source.length && !newlineAt(i) && source[i] !== "\r") i += 1;
  }
  while (i < source.length) {
    const c = source[i];
    const start = line;
    if (newlineAt(i)) {
      line += 1;
      i += 1;
    } else if (/\s/u.test(c)) {
      i += 1;
    } else if (source.startsWith("//", i)) {
      while (i < source.length && !newlineAt(i) && source[i] !== "\r") i += 1;
    } else if (source.startsWith("/*", i)) {
      const close = source.indexOf("*/", i + 2);
      if (close < 0) fail("unterminated comment");
      for (let k = i; k < close; k += 1) if (newlineAt(k)) line += 1;
      i = close + 2;
    } else if (c === '"' || c === "'") {
      let value = "";
      i += 1;
      for (;;) {
        const d = source[i];
        if (d === undefined || d === "\n" || d === "\r") fail("unterminated string");
        if (d === c) break;
        if (d === "\\") {
          value += escape();
          continue;
        }
        value += d;
        i += 1;
      }
      i += 1;
      emit({ kind: "string", value, line: start });
    } else if (c === "`") {
      i += 1;
      const chunk = templateChunk();
      if (chunk.ended) {
        emit({ kind: "string", value: chunk.value, line: start });
      } else {
        emit({ kind: "template", line: start });
        emit({ kind: "punct", text: "${", line });
        templates.push(depth);
      }
    } else if (c === "}" && templates.length > 0 && templates[templates.length - 1] === depth) {
      // The end of a `${...}`: back into the template's text.
      i += 1;
      templates.pop();
      if (templateChunk().ended) {
        emit({ kind: "punct", text: "`", line });
      } else {
        emit({ kind: "punct", text: "${", line });
        templates.push(depth);
      }
    } else if (c === "/" && regexAllowed()) {
      let inClass = false;
      i += 1;
      for (;;) {
        const d = source[i];
        if (d === undefined || newlineAt(i) || d === "\r") fail("unterminated regex");
        if (d === "\\") {
          i += 2;
          continue;
        }
        if (d === "[") inClass = true;
        else if (d === "]") inClass = false;
        else if (d === "/" && !inClass) break;
        i += 1;
      }
      i += 1;
      while (i < source.length && /[a-z]/.test(source[i])) i += 1;
      emit({ kind: "regex", line: start });
    } else if (c === "\\") {
      fail("an identifier spelled with escapes");
    } else if (/\d/.test(c) || (c === "." && /\d/.test(source[i + 1] ?? ""))) {
      NUMBER.lastIndex = i;
      const m = NUMBER.exec(source) ?? fail("bad number");
      i += m[0].length;
      emit({ kind: "number", line: start });
    } else {
      NAME.lastIndex = i;
      const m = NAME.exec(source);
      if (m) {
        i += m[0].length;
        emit({ kind: "name", text: m[0], line: start });
      } else {
        if (c === "{") depth += 1;
        if (c === "}") depth -= 1;
        const pair = source.slice(i, i + 2);
        const width = pair === "++" || pair === "--" ? 2 : c.codePointAt(0)! > 0xffff ? 2 : 1;
        const text = source.slice(i, i + width);
        const punct: Token = { kind: "punct", text, line: start };
        if (c === "(") {
          // `q.for(1)` calls a method named for: not a condition.
          const prev = tokens[tokens.length - 1];
          const beforePrev = tokens[tokens.length - 2];
          const property = beforePrev?.kind === "punct" && (beforePrev.text === "." || beforePrev.text === "#");
          parens.push(property ? undefined : prev);
        }
        if (c === ")") {
          const opener = parens.pop();
          const word = opener?.kind === "name" ? opener.text : "";
          // `for await (...)`: the word before "(" is await, after for.
          const at = tokens.indexOf(opener!);
          const forAwait = word === "await" && isNameToken(tokens[at - 1], "for") &&
            !(tokens[at - 2]?.kind === "punct" && [".", "#"].includes((tokens[at - 2] as { text: string }).text));
          punct.afterCondition = CONDITION_WORDS.has(word) || forAwait;
        }
        emit(punct);
        i += width;
      }
    }
  }
  if (templates.length > 0) fail("unterminated template expression");
  return tokens;
}

function isNameToken(t: Token | undefined, text: string): boolean {
  return t?.kind === "name" && t.text === text;
}

function launchSites(source: string, file = path.join(packageRoot, "src", "case.ts")): number[] {
  const tokens: Token[] = tokenize(source);
  const found = new Set<number>();
  const at = (k: number): Token | undefined => tokens[k];
  const isPunct = (t: Token | undefined, text: string) => t?.kind === "punct" && t.text === text;
  const isName = (t: Token | undefined, text?: string) =>
    t?.kind === "name" && (text === undefined || t.text === text);

  // Every name declared by `const|let|var name = createRequire(` loads
  // modules like require. Any other use of createRequire (an alias, a typed
  // binding, an assignment) is a hit.
  const requirers = new Set(["require"]);
  tokens.forEach((t, k) => {
    if (!isName(t, "createRequire")) return;
    const importedPlain = isPunct(at(k - 1), "{") && isPunct(at(k + 1), "}") &&
      isName(at(k - 2), "import");
    const declared = ["const", "let", "var"].some((word) => isName(at(k - 3), word));
    const bound = declared && isPunct(at(k + 1), "(") && isPunct(at(k - 1), "=") &&
      isName(at(k - 2));
    if (bound) requirers.add((at(k - 2) as { text: string }).text);
    else if (!importedPlain) found.add(t.line);
  });

  tokens.forEach((t, k) => {
    if (t.kind === "string" && (t.value === "git" || LAUNCH_MODULES.has(t.value) ||
      LAUNCH_NAMES.has(t.value) || REFLECTIVE_KEYS.has(t.value))) {
      found.add(t.line);
    }
    if (t.kind !== "name") return;
    if (LAUNCH_NAMES.has(t.text) || ENUMERATING_NAMES.has(t.text)) found.add(t.line);
    // constructor, prototype and __proto__ as names: only a class
    // constructor (`constructor(`) and Object.prototype are allowed, so
    // `{ constructor: make } = fn` and `f.constructor` are hits.
    if (REFLECTIVE_KEYS.has(t.text)) {
      const classConstructor = t.text === "constructor" && isPunct(at(k + 1), "(");
      const objectPrototype = t.text === "prototype" && isPunct(at(k - 1), ".") &&
        isName(at(k - 2), "Object");
      if (!classConstructor && !objectPrototype) found.add(t.line);
    }
    // Every module named after `from`, `import` or a requirer must be allowed.
    const next = at(k + 1);
    const loaded = (t.text === "from" || t.text === "import") && next?.kind === "string" ? next
      : (t.text === "import" || requirers.has(t.text)) && isPunct(next, "(") && at(k + 2)?.kind === "string"
        ? at(k + 2) : undefined;
    if (loaded?.kind === "string" && !allowedSpecifier(loaded.value, file)) found.add(t.line);
    // process, global and Reflect anywhere (a property named process,
    // `x.process`, is not the global). Listed lines live in TOKEN_ALLOWED.
    const property = isPunct(at(k - 1), ".") || isPunct(at(k - 1), "#");
    if (AMBIENT_NAMES.has(t.text) && !property) found.add(t.line);
    // executor.ts runs arbitrary commands in a shell, so importing it is a
    // launch too; only index.ts may (listed in TOKEN_ALLOWED).
    if (loaded?.kind === "string" &&
      (/(?:^|\/)executor(?:\.[cm]?[jt]s)?$/.test(loaded.value) || isExecutor(loaded.value, file))) {
      found.add(t.line);
    }
    // `name("plain string")` or `name("plain string",)`.
    const plainCall = () => isPunct(at(k + 1), "(") && at(k + 2)?.kind === "string" &&
      (isPunct(at(k + 3), ")") || (isPunct(at(k + 3), ",") && isPunct(at(k + 4), ")")));
    // A dynamic import whose argument is not a plain string.
    if (t.text === "import" && isPunct(at(k + 1), "(") && !plainCall()) found.add(t.line);
    // A requirer anywhere but its own declaration or a plain call: wrapped
    // in parentheses, called optionally, copied, or handed on.
    if (requirers.has(t.text)) {
      const declaration = ["const", "let", "var"].some((word) => isName(at(k - 1), word)) &&
        isPunct(at(k + 1), "=") && isName(at(k + 2), "createRequire");
      if (!declaration && !plainCall()) found.add(t.line);
    }
  });
  return Array.from(found).sort((a, b) => a - b);
}

describe("ratchet", () => {
  it("detects planted launches", () => {
    const cases: Array<[string, number[]]> = [
      ['import { spawn } from "node:child_process";', [1]],
      ['import * as cp from "child_process";', [1]],
      ['export { exec } from "node:child_process";', [1]],
      ['const cp = require("child_process");', [1]],
      ['import cp = require("node:child_process");', [1]],
      ["const cp = require(name);", [1]],
      ['const cp = await import("node:" + "child_process");', [1]],
      ['import { Worker } from "node:worker_threads";', [1]],
      ['const req = createRequire(import.meta.url);\nreq(name);', [2]],
      ['const req = createRequire(import.meta.url);\nreq("node:child_process");', [2]],
      ['const req = createRequire(import.meta.url);\nreq("@coding-adventures/starlark-interpreter");', []],
      ['const req = createRequire(import.meta.url);\nreq("@scope/pkg");', [2]],
      ['const m = "child_process";', [1]],
      ['process.binding("spawn_sync");', [1]],
      ['process.dlopen(module, "x.node");', [1]],
      ["eval(code);", [1]],
      ['new Function("return 1")();', [1]],
      ['Bun.spawn(["x"]);', [1]],
      ['new Deno.Command("x");', [1]],
      ['const argv = ["git", "diff"];', [1]],
      ["const argv = [`git`];", [1]],
      ["// spawn and git in a comment\nconst x = 1;", []],
      ['console.log("run git diff");', []],
      ["const m = /x/.exec(line);", []],
      ['import * as fs from "node:fs";', []],
      ['const x = await import("./local.js");', []],
      // The lexer keeps regexes, division, templates and escapes apart.
      ['const re = /["\'`]/;\nconst argv = ["git"];', [2]],
      ['const half = a / b; const m = "child_process";', [1]],
      ["const s = `a${ `${x}` }b`;\nconst t = \"git\";", [2]],
      ["const s = `${eval(x)}`;", [1]],
      ['const s = `${a}${/["]/.source}`;\n"git";', [2]],
      ['const n = `${a}` / 2; const m = "cluster";', [1]],
      ['const m = "child\\u005fprocess";', [1]],
      ["const m = 'child\\x5fprocess';", [1]],
      ["/* git\n\n */\neval(x);", [4]],
      ['const r = { x: "}" };\nconst s = `${r}`;\n"git";', [3]],
      ['import { createRequire as load } from "node:module";', [1]],
      ['const req: NodeRequire = createRequire(import.meta.url);', [1]],
      ['let req;\nreq = createRequire(import.meta.url);', [2]],
      // A wrong regex/division guess must not hide code (security review).
      ['const half = n++ / 2; eval(code); const q = n / n;', [1]],
      ['const r = total! / 2; eval(code); const z = r / r;', [1]],
      ['if (a) /"/.test("x");\nrequire("child_process");\n//"', [2]],
      ['export default /"/;\nrequire("child_process");\n//"', [2]],
      ['for await (const x of y) /"/.test(x);\n"git";\n//"', [2]],
      ['const r = stats.in / 2; eval(code); const z = r / r;', [1]],
      ['const argv = [n++ / 2, "git", "diff", 3 / 4];', [1]],
      ['const a = (b) / 2;\nconst c = "cluster";', [2]],
      ['const a = (x) => /"/.test(x);\n"git";', [2]],
      ['const req = createRequire(import.meta.url);\n(req)(name);', [2]],
      ['const req = createRequire(import.meta.url);\nreq?.(name);', [2]],
      ['const req = createRequire(import.meta.url);\nconst r = req;', [2]],
      ['const req = createRequire(import.meta.url);\nreq(\n  "./local.js",\n);', []],
      // Only allowlisted modules load (security review round 3), and a
      // relative path must stay under src/ or scripts/ (round 4).
      ['import { x } from "../../node_modules/tinyexec/dist/main.mjs";', [1]],
      ['import { x } from "../tests/support.js";', [1]],
      ['import { x } from "./zz/../../package.json";', [1]],
      ['const req = createRequire(import.meta.url);\nreq("../../lib/evil.mjs");', [2]],
      ['process.execve?.("/bin/sh", ["sh"]);', [1]],
      ['process?.execve("/bin/sh", ["sh"]);', [1]],
      ['process.exit(1); process.env.X; process.stdout.write("x");', [1]],
      // Round-5 review: process aliased or indexed, a literal reflective key.
      ["const p = [process][0];", [1]],
      ["const p = /**/process/**/ as unknown;", [1]],
      ['const p = process ?? x; p["execve"]("/bin/sh", []);', [1]],
      ["const g = global;", [1]],
      ['f["constructor"]("code")();', [1]],
      ['const k = "execve";', [1]],
      // Round-6 review.
      ["const { constructor: make } = (() => 0) as unknown as { constructor: Body };", [1]],
      ["const f = (async () => 0).constructor;", [1]],
      ["const p = Object.getOwnPropertyDescriptors(x);", [1]],
      ["class A { constructor() {} }", []],
      ["const ok = Object.prototype.hasOwnProperty.call(a, b);", []],
      ['process.env.PATH = dir + ":" + process.env.PATH;', [1]],
      ["process.env.PATH ??= dir;", [1]],
      ["process.env.X += y;", [1]],
      ["delete process.env.X;", [1]],
      ["Object.assign(process.env, extra);", [1]],
      ['process.env["PATH"] = dir;', [1]],
      ["const out = process.env.GITHUB_OUTPUT;", [1]],
      // Round-7 review: writes no operator list can recognise.
      ["(process.env.PATH) = value;", [1]],
      ["process.env.PATH! = value;", [1]],
      ["({ PATH: process.env.PATH } = { PATH: value });", [1]],
      ["for (process.env.PATH of [value]) break;", [1]],
      ['import { executeBuilds } from "./executor.js";', [1]],
      // Round-8 review: executor under another spelling, by identity.
      ['import { executeBuilds } from "./executor.js?fresh";', [1]],
      ['import { executeBuilds } from "./plan.js#x";', [1]],
      ['import { executeBuilds } from "../src/executor.js";', [1]],
      ['import { executeBuilds } from "./zz/../executor";', [1]],
      ['import { helper } from "./executor-helpers.js";', []],
      // Round-9 review: percent escapes and backslashes Node decodes.
      ['import { executeBuilds } from "../exec%75tor.js";', [1]],
      ['import { x } from "./%2e%2e/%2e%2e/node_m%6fdules/tinyexec/dist/main.mjs";', [1]],
      ["import { x } from './zz\\\\..\\\\plan.js';", [1]],
      ["const keys = Reflect.ownKeys(value);", [1]],
      ["const x = obj.process;", []],
      ['import proc from "process";', [1]],
      ['import { Session } from "node:inspector/promises";', [1]],
      ['import * as repl from "node:repl";', [1]],
      ['import { run } from "node:test";', [1]],
      ['import "node:sqlite";', [1]],
      ['export * from "some-package";', [1]],
      ['import * as fs from "node:fs";\nimport { x } from "../src/x.js";', []],
      ['const m = require.resolve(name);', [1]],
      ['process.getBuiltinModule(name);', [1]],
      ['import * as vm from "node:vm";', [1]],
      // Line breaks change what ++, ! and a property named for mean.
      ["let n = 1\n++/`/.lastIndex\neval(x)\n// `", [3]],
      ['a\n!/`/.test("a")\neval(x)\n// `', [3]],
      ["const y = q.for(1) / 2; eval(x); const z = r / r;", [1]],
    ];
    for (const [source, lines] of cases) {
      expect(launchSites(source), source).toEqual(lines);
    }
  });

  it("refuses source it cannot read with certainty", () => {
    for (const source of [
      'const s = "abc',
      "const s = 'abc\n';",
      "const s = `abc",
      "const s = `${x`;",
      "/* never closed",
      "const re = /abc",
      "\\u0065val(x);",
      // Places where a `/` could be a regex or division.
      "function f() {}\n/x/.test(a);",
      "const of = 4; const h = of / 2;",
      "async function f() { await /x/.exec(a); }",
      // A line that starts with `/` after an operand (ASI may apply).
      'let x: string[]\n/`/.test("a")',
      'import * as fs from "node:fs"\n/`/.test("a")',
      "type T = string\n/x/.test(a)",
    ]) {
      expect(() => launchSites(source), source).toThrow(/ratchet lexer/);
    }
  });

  it("finds launches only in gitexec.ts and executor.ts", () => {
    // Every hit outside the launchers must be an exactly listed line.
    const offenders = scannedFiles().flatMap((file) => {
      // Split where the lexer counts a line, so a hit's number names the
      // line it is on.
      const source = fs.readFileSync(file, "utf-8");
      const lines = source.split(/\r\n|[\n\r\u2028\u2029]/);
      return launchSites(source, file).map(
        (line) => `${path.relative(packageRoot, file).split(path.sep).join("/")}: ${lines[line - 1].trim()}`,
      );
    });
    expect([...offenders].sort(), "start git through gitexec.ts").toEqual([...TOKEN_ALLOWED].sort());
  });

  it("holds only source and data files the ratchet reads", () => {
    // A file the scan skips (.tsx, .cts, a renamed script) could hold a
    // launch, so every file must be one it reads or plain data.
    const unread = [
      ...listFiles(path.join(packageRoot, "src")),
      ...listFiles(path.join(packageRoot, "scripts")),
    ].filter((file) => !SCANNED.test(file) && !/\.json$/.test(file));
    expect(unread).toEqual([]);
  });

  it("finds launch words in raw text only where allowed", () => {
    // A second check that uses no lexer: if tokenize ever misreads a file,
    // a launch word still shows here. Each allowed line is listed exactly.
    const found = scannedFiles().flatMap((file) => {
      const source = fs.readFileSync(file, "utf-8");
      const requirer = requirerText(source);
      return source.split("\n").flatMap((text) =>
        RAW_LAUNCH_TEXT.test(text) || escapingRelativePath(text, file) || requirer?.test(text)
          ? [`${path.relative(packageRoot, file).split(path.sep).join("/")}: ${text.trim()}`] : []);
    });
    // readdir order is the filesystem's, so compare sorted.
    expect([...found].sort()).toEqual([...RAW_ALLOWED].sort());
  });

  it("names a requirer's every line", () => {
    const pattern = requirerText("const load: NodeRequire = createRequire(import.meta.url);\n");
    expect(pattern?.test('load("../../lib/evil.mjs")')).toBe(true);
    expect(pattern?.test("const loaded = 1; // reload")).toBe(false);
    expect(requirerText("const x = 1;")).toBeNull();
  });

  it("relative paths must stay under src/ and scripts/", () => {
    const file = path.join(packageRoot, "src", "hasher.ts");
    for (const text of [
      'import { x } from "../../node_modules/tinyexec/dist/main.mjs";',
      'const m = await import("../tests/support.js");',
      "export * from '../package.json';",
    ]) {
      expect(escapingRelativePath(text, file), text).toBe(true);
    }
    for (const text of [
      'import { x } from "./plan.js";',
      'new URL("./language-source-input-registry.json", import.meta.url)',
      '//     logic-gates = { path = "../logic-gates" }',
      'if (relative !== "" && !relative.startsWith("../")) {',
      '  "../directed_graph",',
      'import { y } from "../scripts/sync-source-input-registry.mjs";',
    ]) {
      expect(escapingRelativePath(text, file), text).toBe(false);
    }
  });

  it("raw text check catches what a lexer could miss", () => {
    for (const text of [
      'if (a) /`/.test("x"); import * as cp from "node:child_process";',
      "const r = total! / 2; eval(code);",
      'const s = "git";',
      "const x = await import(name);",
      "const p = process.getBuiltinModule;",
      'import("data:text/javascript,1");',
      // Round-2 review: what a misread `/` could hide must still show here.
      'import * as cp from "node:child\\u005fprocess"',
      "const cp = req\\x75ire(name);",
      "const cp = import",
      "const cp = import /* x */ (name);",
      "const cp = require",
      "const r = (require)(name);",
      'process["getBuiltin" + "Module"]',
      'const p = process as unknown as Record<string, unknown>;',
      "const p = process;",
      "f(process, x);",
      "const { [k]: g } = process;",
      'Reflect.get(process, "x");',
      "globalThis[k];",
      "Module._load(name);",
      // Round-9 review.
      'import { executeBuilds } from "../exec%75tor.js";',
      'import { x } from "./%2e%2e/%2e%2e/node_m%6fdules/tinyexec/dist/main.mjs";',
      "import { x } from './a\\\\..\\\\b.js';",
      // Round-8 review.
      'import { executeBuilds } from "./executor.js?fresh";',
      "import { executeBuilds } from '../src/x/../executor.js';",
      "// @ts-expect-error -- the query string",
      "/* @ts-ignore */",
      "// @ts-nocheck",
      // Round-7 review.
      "(process.env.PATH) = value;",
      "for (process.env.PATH of [value]) break;",
      'import { executeBuilds } from "./executor.js";',
      "const keys = Reflect.ownKeys(value);",
      // Round-6 review.
      "const { constructor: make } = (() => 0) as unknown as { constructor: Body };",
      "Object.values(Object.getOwnPropertyDescriptors(Object.getPrototypeOf(() => 0)))",
      "process.env.PATH = dir + path.delimiter + (process.env.PATH ?? \"\");",
      "process.env.PATH ??= dir;",
      "Object.assign(process.env, { NODE_OPTIONS: x });",
      "delete process.env.GIT_DIR;",
      "x = Function.prototype;",
      // Round-5 review.
      "const p = [process][0] as unknown as Record<string, Exec>;",
      "const p = /**/process/**/ as unknown;",
      "x = [global][0];",
      'f["constructor"]("glo" + "bal")();',
      'p["execve"]("/bin/sh", []);',
      // Round-4 review.
      'process.execve?.("/bin/sh", ["sh", "-c", "x"]);',
      "process .execve(file, args);",
      'import { x } from "../../node_modules/tinyexec/dist/main.mjs";',
      // Round-3 review.
      'import proc from "process";',
      'import { Session } from "node:inspector/promises";',
      "import * as repl from 'node:repl';",
      'export { run } from "node:test";',
      'const p = global["process"];',
      "global.process;",
      'f["constr" + "uctor"]("x")();',
    ]) {
      expect(RAW_LAUNCH_TEXT.test(text), text).toBe(true);
    }
    for (const text of [
      "const data: string[] = []; // starlark-vm",
      'import { spawn } from "./local.js";',
      "import type { Plan } from './plan.js';",
      "import * as fs from 'node:fs';",
      "const here = dirname(fileURLToPath(import.meta.url));",
      "// tests require BUILD maps; a processor; process_count",
      "import { x } from './x.js'; export * from './y.js';",
      "class A { constructor(readonly code: string) {} }",
      "!Object.prototype.hasOwnProperty.call(packageSnapshot.buildFiles, \"BUILD\")",
    ]) {
      expect(RAW_LAUNCH_TEXT.test(text), text).toBe(false);
    }
  });
});

// A quoted relative path after from or import whose target leaves src/ and
// scripts/. Raw text, no lexer. (Every other load shape is raw launch text
// already: require, import(, and each line naming a requirer.)
function escapingRelativePath(text: string, file: string): boolean {
  const loads = /(?:\bfrom|\bimport)\s*\(?\s*(["'`])(\.\.?\/[^"'`]*)\1/g;
  for (const match of text.matchAll(loads)) {
    if (!allowedSpecifier(match[2], file)) return true;
  }
  return false;
}

// Every name a file binds to createRequire(...), as one raw-text pattern:
// any line naming one is launch text, so a call that loads code from
// outside src/ cannot hide behind a misread `/`.
function requirerText(source: string): RegExp | null {
  const names = [...source.matchAll(/\b([A-Za-z_$][\w$]*)\s*(?::[^=\n]*)?=\s*createRequire\b/g)]
    .map((match) => match[1].replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  return names.length === 0 ? null : new RegExp(`(?<![\\w$])(?:${names.join("|")})(?![\\w$])`);
}

// Source files the ratchet reads, under src/ and scripts/.
const SCANNED = /\.(?:ts|mts|cts|tsx|js|mjs|cjs|jsx)$/;

function scannedFiles(): string[] {
  const files = [
    ...listFiles(path.join(packageRoot, "src")),
    ...listFiles(path.join(packageRoot, "scripts")),
  ].filter((file) => SCANNED.test(file));
  expect(files.length).toBeGreaterThan(10);
  return files.filter((file) =>
    !(path.dirname(file) === path.join(packageRoot, "src") && LAUNCHERS.has(path.basename(file))));
}

/**
 * Launch text in a raw line, read with no lexer, so no misread `/` can hide
 * it. It names what could start a program, and also what could spell or
 * reach one indirectly:
 *
 * ```
 * child_process, eval, getBuiltinModule...  launch modules and names
 * \u, \x                                     an escape could spell one
 * require( require. (require) =require       any require but prose
 * import not followed by a static form      a dynamic import, however spaced
 * process[ process) process; process as     process handed on or indexed
 * Reflect other than Reflect.ownKeys,       reflection
 * globalThis, Module._load, "node:module"
 * ```
 *
 * A rule may end at the end of the line (`require` then a line break), so a
 * call split across lines is still a hit.
 */
const RAW_LAUNCH_TEXT = new RegExp([
  "child_process", "worker_threads", "cluster", "\\beval\\b", "\\bFunction\\b",
  "binding", "dlopen", "getBuiltinModule", "createRequire", "\\bBun\\b", "\\bDeno\\b",
  "[\"'`]git[\"'`]", "[\"'`](?:node:)?(?:vm|inspector|module)[\"'`]", "[\"'`]data:",
  "\\.constructor\\b", "\\\\[ux]",
  "\\brequire\\s*(?:[(/?.,;=\\[)!]|$)", "[=(,]\\s*require\\b",
  "\\bimport\\b(?!\\s*\\.\\s*meta\\b)(?!\\s+(?:type\\s+)?[{*A-Za-z_$\"'])",
  "\\bReflect\\b", "\\bglobalThis\\b",
  "\\b_load\\b", "_resolveFilename", "_compile\\b",
  // process anywhere but directly before a listed member (so aliased,
  // indexed, wrapped in comments, spaced, or process.execve); global anywhere.
  "\\bprocess\\b", "\\bglobal\\b", "node_modules[/\\\\]",
  // constructor except a class constructor, prototype except
  // Object.prototype, __proto__, and own-key enumeration.
  "\\bconstructor\\b(?!\\s*\\()", "(?<!\\bObject\\.)\\bprototype\\b", "\\b__proto__\\b",
  `\\b(?:${[...ENUMERATING_NAMES].join("|")})\\b`,
  // Importing executor, which runs arbitrary shell commands, under any
  // relative spelling (`./executor.js?fresh`).
  "executor(?:\\.[cm]?[jt]s)?[\"'`]", "[\"'`]\\.{1,2}/[^\"'`]*executor",
  // A relative specifier with a percent escape or a backslash, which Node
  // decodes and path.resolve does not (round-9 review).
  "[\"'`]\\.{1,2}/[^\"'`]*[%\\\\]",
  // A type-check suppression could let a spelling the lexer reads one way
  // compile another (round-8 review); the tree has none.
  "@ts-(?:expect-error|ignore|nocheck)\\b",
  // Launch names and reflective keys as string literals (f["constructor"]).
  `[\"'\`](?:${[...LAUNCH_NAMES, ...REFLECTIVE_KEYS].join("|")})[\"'\`]`,
  // The process object by another name, and keys built by concatenation.
  "[\"'`](?:node:)?process[\"'`]",
  "\\[\\s*[\"'`][^\"'`]*[\"'`]\\s*\\+",
  // A module named after from or import that is not relative or allowed.
  `\\b(?:from|import)\\s*(["'])(?!\\.\\.?/)(?!(?:${[...ALLOWED_SPECIFIERS]
    .map((name) => name.replace(/[.*+?^${}()|[\]\\/]/g, "\\$&")).join("|")})\\1)`,
].join("|"));

// Every line outside the launchers that the token rules flag, as
// "file: trimmed line": the process uses the CLI needs, the reflection
// graph-diff uses on plain data, and index.ts's (and reporter.ts's type-only)
// import of executor.
const TOKEN_ALLOWED = [
  "scripts/sync-source-input-registry.mjs: const mode = process.argv.slice(2);",
  "scripts/sync-source-input-registry.mjs: const temp = `${packaged}.${process.pid}.tmp`;",
  'src/index.ts: import { executeBuilds } from "./executor.js";',
  "src/index.ts: const outputPath = process.env.GITHUB_OUTPUT;",
  "src/index.ts: let current = path.resolve(start ?? process.cwd());",
  "src/index.ts: args: argv ?? process.argv.slice(2),",
  "src/index.ts: process.exit(code);",
  "src/index.ts: process.exit(2);",
  "src/index.ts: process.exit(1);",
  "src/reporter.ts: process.stdout.write(report);",
  'src/reporter.ts: import type { BuildResult } from "./executor.js";',
  "src/graph-diff.ts: const keys = Reflect.ownKeys(value);",
  "src/graph-diff.ts: const keys = Reflect.ownKeys(value);",
  "src/graph-diff.ts: const keys = Reflect.ownKeys(value);",
];

// Every line outside the launchers that holds launch text, as
// "file: trimmed line": prose about Go's go.mod `require`, the starlark
// evaluator's createRequire (which the token rules follow), and the
// validator's Unicode escapes, and comments that say "process" or "global".
const RAW_ALLOWED = [
  "src/resolver.ts: * Handles both single-line `require` directives and `require (...)` blocks.",
  'src/resolver.ts: if (stripped === "require (") {',
  'src/starlark-evaluator.ts: import { createRequire } from "node:module";',
  "src/starlark-evaluator.ts: const req = createRequire(import.meta.url);",
  "src/starlark-evaluator.ts: const { StarlarkInterpreter: Interpreter } = req(",
  "src/resolver.ts: * Trim only spaces and tabs (`String.prototype.trim` also eats NBSP, ...).",
  ...TOKEN_ALLOWED,
  // Prose that names a process or a global (comments, not code).
  "src/cache.ts: * To prevent corruption if the process is interrupted mid-write, we write to",
  "src/cache.ts: * corruption if the process is interrupted mid-write.",
  "src/graph-diff.ts: * launches a process, consults a clock, uses randomness, or accesses a network.",
  "src/graph-diff.ts: * process-free seam underneath them: callers supply already-materialized",
  "src/hasher.ts: /** Resolve all seven registry roles without treating a scoped selector as global. */",
  "src/plan.ts: * process is interrupted.",
  "src/resolver.ts: * This helper is used by parsePythonDeps to process individual lines",
  "src/starlark-evaluator.ts: * append a dict to a global ``_targets`` list. Each dict has these keys:",
  "src/starlark-evaluator.ts: * append a dict to the global ``_targets`` list. After evaluation, we read",
  "src/toolchain-detection.ts: * Keeping the boundary process-free has two useful consequences.  Tests can",
  "src/validator.ts: * path, reads the environment, launches a process, or accesses the network.",
  "src/validator.ts: * process, reads the environment, or accesses the network.",
  "src/validator.ts: encoded += `\\\\u${high.toString(16)}\\\\u${low.toString(16)}`;",
  'src/validator.ts: encoded += `\\\\u${scalar.toString(16).padStart(4, "0")}`;',
  "src/validator.ts: return /^[\\u0009-\\u000d\\u001c-\\u0020\\u0085\\u00a0\\u1680\\u2000-\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000]*$/u.test(",
];
