/**
 * Device and browser-storage detection (Spec 13, "Device categories"; slice S3).
 *
 * `analyzer.ts` asks "what OS authority does this code use?". This module asks
 * a second question: "does it reach a *device*, or browser storage?"
 *
 * Its findings start **report-only**: they are printed as *not passed* and do
 * not change the exit status until slice S5. A separate pass with a separate
 * result list means the enforced rules cannot be disturbed.
 *
 *     navigator.clipboard.writeText(t)      -> clipboard:write
 *     window["navigator"]?.serial           -> serial:read, serial:write
 *     navigator[name]                       -> UNRESOLVED  (never a clean pass)
 *     let ctx: AudioContextLike             -> nothing     (a type is not a use)
 *
 * The idea is to follow each *host object* from the name that reaches it,
 * member by member, and to notice when we lose sight of it: a computed member
 * name, or the object being handed to somewhere else.
 *
 * Every walk here is a loop over an explicit stack, never recursion, so deeply
 * nested input cannot overflow the analyzer.
 */

import ts from "typescript";

/** What to do with a device finding the manifest does not declare. */
export type DeviceMode = "report" | "enforce";

export interface DeviceFinding {
  /** `category:action`, `fs:<action>:web-storage`, or null for UNRESOLVED. */
  readonly capability: string | null;
  readonly file: string;
  readonly line: number;
  readonly col: number;
  readonly evidence: string;
}

const MAX_NODES = 250_000;
const MAX_EVIDENCE = 120;
const MAX_CHAIN = 256;
/** Type nodes examined per file before no annotation is believed any more. */
const MAX_TYPE_CHECKS = 20_000;

type Pairs = readonly string[];

const AUDIO: Pairs = Object.freeze(["audio:write"]);
const CLIP_READ: Pairs = Object.freeze(["clipboard:read"]);
const CLIP_WRITE: Pairs = Object.freeze(["clipboard:write"]);
const CLIP_BOTH: Pairs = Object.freeze(["clipboard:read", "clipboard:write"]);
const GPU: Pairs = Object.freeze(["gpu:exec"]);
const SERIAL: Pairs = Object.freeze(["serial:read", "serial:write"]);
const BLUETOOTH: Pairs = Object.freeze(["bluetooth:list", "bluetooth:connect"]);
const HID: Pairs = Object.freeze(["hid:list", "hid:connect"]);
const NOTIFY: Pairs = Object.freeze(["notification:write"]);
const STORE_READ: Pairs = Object.freeze(["fs:read:web-storage"]);
const STORE_WRITE: Pairs = Object.freeze(["fs:write:web-storage"]);
const STORE_BOTH: Pairs = Object.freeze(["fs:read:web-storage", "fs:write:web-storage"]);

/** Names of the global object itself, or of another window's. */
const GLOBAL_NAMES: ReadonlySet<string> = new Set([
  "window",
  "globalThis",
  "self",
  "top",
  "parent",
  "frames",
  "opener",
  "content",
]);
/** Globals that reach a device by being used at all. */
const DEVICE_GLOBALS: ReadonlyMap<string, Pairs> = new Map([
  ["AudioContext", AUDIO],
  ["webkitAudioContext", AUDIO],
  ["Audio", AUDIO],
  ["speechSynthesis", AUDIO],
  ["Notification", NOTIFY],
]);
/** Those also recognised as a member of any object (`deps.win.AudioContext`). */
const ANY_RECEIVER_GLOBALS: ReadonlySet<string> = new Set([
  "AudioContext",
  "webkitAudioContext",
  "speechSynthesis",
  "localStorage",
  "sessionStorage",
  "indexedDB",
]);
const STORAGE_GLOBALS: ReadonlySet<string> = new Set([
  "localStorage",
  "sessionStorage",
  "indexedDB",
]);
const NAVIGATOR_DEVICES: ReadonlyMap<string, Pairs> = new Map([
  ["clipboard", CLIP_BOTH],
  ["gpu", GPU],
  ["serial", SERIAL],
  ["bluetooth", BLUETOOTH],
  ["hid", HID],
]);
const STORAGE_READS: ReadonlySet<string> = new Set(["getItem", "key", "length"]);
const STORAGE_WRITES: ReadonlySet<string> = new Set([
  "setItem",
  "removeItem",
  "clear",
  "deleteDatabase",
]);
const GPU_CONTEXTS: ReadonlySet<string> = new Set([
  "webgpu",
  "webgl",
  "webgl2",
  "experimental-webgl",
]);
const LOOKUPS: readonly string[] = Object.freeze(["querySelector", "getElementById", "getElementsBy"]);
const MEDIA_TYPES: ReadonlySet<string> = new Set([
  "HTMLMediaElement",
  "HTMLAudioElement",
  "HTMLVideoElement",
]);

/**
 * One printable line of at most `MAX_EVIDENCE` characters. Source text is
 * attacker-controlled: a newline in it must not forge a line of the report.
 */
export function printableEvidence(text: string): string {
  let out = "";
  // Only a bounded prefix is examined, however long the source text is.
  for (const char of text.slice(0, MAX_EVIDENCE + 1)) {
    const code = char.codePointAt(0) as number;
    const hidden =
      code < 0x20 || (code >= 0x7f && code <= 0x9f) || (code >= 0x200b && code <= 0x200f) ||
      (code >= 0x2028 && code <= 0x202e) || (code >= 0x2066 && code <= 0x2069);
    if (char === "\n") out += "\\n";
    else if (hidden) out += `\\u${code.toString(16).padStart(4, "0")}`;
    else out += char;
  }
  return out.length > MAX_EVIDENCE || text.length > MAX_EVIDENCE + 1
    ? `${out.slice(0, MAX_EVIDENCE - 3)}...`
    : out;
}

// ── Helper programs (Spec 13, "Helper programs") ───────────────────────────

const PROGRAM_PAIRS: ReadonlyMap<string, Pairs> = new Map([
  ["pbcopy", CLIP_WRITE],
  ["wl-copy", CLIP_WRITE],
  ["pbpaste", CLIP_READ],
  ["wl-paste", CLIP_READ],
  ["xclip", CLIP_BOTH],
  ["xsel", CLIP_BOTH],
  ["afplay", AUDIO],
  ["aplay", AUDIO],
  ["say", AUDIO],
  ["notify-send", NOTIFY],
  ["osascript", NOTIFY],
]);

/** Their work is in their arguments. `env` launches a program named there. */
const SHELLS: ReadonlySet<string> = new Set([
  "sh", "bash", "dash", "zsh", "ksh", "fish", "csh", "tcsh",
  "cmd", "powershell", "pwsh", "env", "busybox",
]);

export interface HelperVerdict {
  readonly pairs: Pairs;
  readonly opaque: boolean;
}

/**
 * The pairs a literal program name reaches. `args` holds its literal
 * arguments, or null when any of them is computed.
 */
export function helperProgram(programPath: string, args: readonly string[] | null): HelperVerdict {
  const segments = programPath.split("\\").join("/").split("/");
  let name = segments[segments.length - 1].toLowerCase();
  if (name.endsWith(".exe")) name = name.slice(0, -4);
  let pairs = PROGRAM_PAIRS.get(name) ?? [];
  if ((name === "xclip" || name === "xsel") && args !== null) {
    // The arguments choose; only explicit literal flags narrow the answer.
    const out = args.some((a) => a === "-o" || a === "-out" || a === "--output");
    const inp = args.some((a) => a === "-i" || a === "-in" || a === "--input");
    if (out && !inp) pairs = CLIP_READ;
    if (inp && !out) pairs = CLIP_WRITE;
  }
  return { pairs, opaque: name === "osascript" || SHELLS.has(name) };
}

const SPAWN_NAMES: ReadonlySet<string> = new Set([
  "spawn",
  "spawnSync",
  "execFile",
  "execFileSync",
  "fork",
  "exec",
  "execSync",
]);
/** Ways to call a function without naming its arguments at the call. */
const INDIRECT: ReadonlySet<string> = new Set(["call", "apply", "bind"]);
const SHELL_SPAWNS: ReadonlySet<string> = new Set(["exec", "execSync"]);

function isProcessSpecifier(node: ts.Node | undefined): boolean {
  return isLiteral(node) && (node.text === "child_process" || node.text === "node:child_process");
}

/** A string literal, a template, or a concatenation involving one. */
function isText(node: ts.Expression): boolean {
  const stack: ts.Expression[] = [node];
  for (let steps = 0; stack.length > 0 && steps < MAX_CHAIN; steps++) {
    const current = unwrap(stack.pop() as ts.Expression);
    if (isLiteral(current) || ts.isTemplateExpression(current)) return true;
    if (ts.isBinaryExpression(current) && current.operatorToken.kind === ts.SyntaxKind.PlusToken) {
      stack.push(current.left, current.right);
    }
  }
  return false;
}

/**
 * Is this expression made of literals alone, and unable to turn on a shell?
 * Anything read from a name, spread, computed or inherited is not.
 */
function isConstant(node: ts.Expression): boolean {
  const stack: ts.Expression[] = [node];
  while (stack.length > 0) {
    const current = unwrap(stack.pop() as ts.Expression);
    const kind = current.kind;
    if (isLiteral(current) || ts.isNumericLiteral(current) || kind === ts.SyntaxKind.TrueKeyword ||
        kind === ts.SyntaxKind.FalseKeyword || kind === ts.SyntaxKind.NullKeyword) {
      continue;
    }
    if (ts.isArrayLiteralExpression(current)) {
      for (const element of current.elements) stack.push(element);
      continue;
    }
    if (!ts.isObjectLiteralExpression(current)) return false;
    for (const property of current.properties) {
      if (!ts.isPropertyAssignment(property)) return false;
      const key = property.name;
      if (!ts.isIdentifier(key) && !isLiteral(key) && !ts.isNumericLiteral(key)) return false;
      if (key.text === "__proto__") return false;
      if (key.text === "shell" && property.initializer.kind !== ts.SyntaxKind.FalseKeyword) return false;
      stack.push(property.initializer);
    }
  }
  return true;
}

/** The name or call at the bottom of `a.b[c].d`. */
function chainRoot(node: ts.Expression): ts.Expression {
  let current = unwrap(node);
  while (ts.isPropertyAccessExpression(current) || ts.isElementAccessExpression(current) ||
      ts.isAwaitExpression(current)) {
    current = unwrap(current.expression);
  }
  return current;
}

function isExported(node: ts.VariableStatement | ts.ImportEqualsDeclaration): boolean {
  return ts.getModifiers(node)?.some((m) => m.kind === ts.SyntaxKind.ExportKeyword) ?? false;
}

// ── Small syntax helpers ───────────────────────────────────────────────────

function isLiteral(node: ts.Node | undefined): node is ts.StringLiteral | ts.NoSubstitutionTemplateLiteral {
  return node !== undefined && (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node));
}

/** Parentheses, casts and `!` change the type, never the value. */
function isWrapper(node: ts.Node): boolean {
  return (
    ts.isParenthesizedExpression(node) ||
    ts.isAsExpression(node) ||
    ts.isNonNullExpression(node) ||
    ts.isTypeAssertionExpression(node) ||
    ts.isSatisfiesExpression(node)
  );
}

function unwrap(node: ts.Expression): ts.Expression {
  let current = node;
  while (isWrapper(current)) current = (current as ts.ParenthesizedExpression).expression;
  return current;
}

/** The member named by `a.b` / `a["b"]`, or null when it is computed. */
function memberName(node: ts.PropertyAccessExpression | ts.ElementAccessExpression): string | null {
  if (ts.isPropertyAccessExpression(node)) return node.name.text;
  const argument = unwrap(node.argumentExpression);
  return isLiteral(argument) || ts.isNumericLiteral(argument) ? argument.text : null;
}

function calleeName(expression: ts.Expression): string | null {
  const target = unwrap(expression);
  if (ts.isIdentifier(target)) return target.text;
  if (ts.isPropertyAccessExpression(target) || ts.isElementAccessExpression(target)) {
    return memberName(target);
  }
  return null;
}

/** Is this identifier read as a value (not a declaration or member name)? */
function isValueReference(node: ts.Identifier): boolean {
  const parent = node.parent;
  if (ts.isShorthandPropertyAssignment(parent)) return true;
  if (ts.isPropertyAccessExpression(parent)) return parent.expression === node;
  if (ts.isQualifiedName(parent)) return false;
  if (ts.isBindingElement(parent)) return parent.initializer === node;
  if (ts.isImportSpecifier(parent)) return false;
  if (ts.isExportSpecifier(parent)) {
    // `export { navigator as nav }` hands the local value to another file.
    const local = parent.propertyName ?? parent.name;
    return local === node && parent.parent.parent.moduleSpecifier === undefined;
  }
  if (ts.isImportClause(parent) || ts.isNamespaceImport(parent)) return false;
  if (ts.isLabeledStatement(parent) || ts.isBreakOrContinueStatement(parent)) return false;
  if (ts.isJsxAttribute(parent)) return false;
  if (ts.isMetaProperty(parent)) return false;
  return (parent as { name?: ts.Node }).name !== node;
}

function bindingNames(name: ts.BindingName, out: Set<string>): void {
  const stack: ts.BindingName[] = [name];
  while (stack.length > 0) {
    const current = stack.pop() as ts.BindingName;
    if (ts.isIdentifier(current)) {
      out.add(current.text);
    } else {
      for (const element of current.elements) {
        if (ts.isBindingElement(element)) stack.push(element.name);
      }
    }
  }
}

/** Type names whose values are certainly not the browser's global object. */
const DATA_TYPES: ReadonlySet<string> = new Set([
  "Array", "ReadonlyArray", "Set", "Map", "Date",
  "Int8Array", "Uint8Array", "Uint8ClampedArray", "Int16Array", "Uint16Array",
  "Int32Array", "Uint32Array", "Float32Array", "Float64Array",
]);
const PRIMITIVE_TYPES: ReadonlySet<ts.SyntaxKind> = new Set([
  ts.SyntaxKind.NumberKeyword,
  ts.SyntaxKind.StringKeyword,
  ts.SyntaxKind.BooleanKeyword,
  ts.SyntaxKind.BigIntKeyword,
  ts.SyntaxKind.SymbolKeyword,
  ts.SyntaxKind.UndefinedKeyword,
  ts.SyntaxKind.NeverKeyword,
  ts.SyntaxKind.LiteralType,
]);

/**
 * Answers "is a value of this declared type certainly not a `Window` or
 * `Navigator`?" for one file.
 *
 * Aliases, enums and classes declared at the top of the same file are looked
 * through; an imported, merged or unknown name is a doubt, and a doubt answers
 * no. The declarations are indexed once, verdicts are remembered by name, and
 * the total work is capped: past the cap no annotation hides anything.
 */
class TypeVerdicts {
  private declarations: Map<string, ts.Statement | null> | null = null;
  private readonly verdicts = new Map<string, boolean>();
  private budget = MAX_TYPE_CHECKS;

  constructor(private readonly sourceFile: ts.SourceFile) {}

  /** Top-level type names; null for a name declared more than once. */
  private index(): Map<string, ts.Statement | null> {
    if (this.declarations === null) {
      this.declarations = new Map();
      for (const s of this.sourceFile.statements) {
        if (!ts.isTypeAliasDeclaration(s) && !ts.isEnumDeclaration(s) && !ts.isClassDeclaration(s) &&
            !ts.isInterfaceDeclaration(s)) {
          continue;
        }
        const name = s.name?.text;
        if (name !== undefined) this.declarations.set(name, this.declarations.has(name) ? null : s);
      }
    }
    return this.declarations;
  }

  clearlyNotHost(type: ts.TypeNode): boolean {
    const root = ts.isTypeReferenceNode(type) && ts.isIdentifier(type.typeName) ? type.typeName.text : null;
    const visited = new Set<string>();
    const stack: ts.TypeNode[] = [type];
    const no = (): boolean => {
      if (root !== null) this.verdicts.set(root, false);
      return false;
    };
    while (stack.length > 0) {
      if (this.budget-- <= 0) return false;
      const current = stack.pop() as ts.TypeNode;
      if (PRIMITIVE_TYPES.has(current.kind) || ts.isArrayTypeNode(current) || ts.isTupleTypeNode(current)) {
        continue;
      }
      if (ts.isUnionTypeNode(current)) {
        if (current.types.length > this.budget) return false;
        for (const member of current.types) stack.push(member);
        continue;
      }
      if (!ts.isTypeReferenceNode(current) || !ts.isIdentifier(current.typeName)) return no();
      const name = current.typeName.text;
      const known = this.verdicts.get(name);
      if (known === false) return no();
      if (known === true || visited.has(name)) continue;
      visited.add(name);
      const local = this.index().get(name);
      if (local === undefined) {
        if (!DATA_TYPES.has(name)) return no();
      } else if (local === null) {
        return no();
      } else if (ts.isTypeAliasDeclaration(local)) {
        stack.push(local.type);
      } else if (!ts.isEnumDeclaration(local) && !(ts.isClassDeclaration(local) && !local.heritageClauses)) {
        return no();
      }
    }
    for (const name of visited) this.verdicts.set(name, true);
    return true;
  }
}

/**
 * Does this declaration make `name` something other than the host's global?
 *
 * For `window` and `navigator` the bar is high: only a *parameter* whose
 * declared type is clearly not the browser's. An untyped, `any` or unfamiliar
 * one may well be the host, injected or copied, so it hides nothing. The other
 * names (`parent`, `top`, `self`, ...) are ordinary variable names, hidden by
 * any local declaration not typed as a window.
 */
function hides(
  declaration: ts.VariableDeclaration | ts.ParameterDeclaration,
  name: string,
  types: TypeVerdicts,
  sourceFile: ts.SourceFile,
): boolean {
  const type = declaration.type;
  if (name === "window" || name === "navigator") {
    return ts.isParameter(declaration) && type !== undefined && types.clearlyNotHost(type);
  }
  // Whole words only: `WindowType` is not the browser's `Window`.
  return !/\b(Window|Navigator|typeof globalThis)\b/.test(type?.getText(sourceFile) ?? "");
}

/** The names a scope declares that hide a host global of the same name. */
function declaredIn(scope: ts.Node, types: TypeVerdicts, sourceFile: ts.SourceFile): ReadonlySet<string> {
  const names = new Set<string>();
  const addVariable = (declaration: ts.VariableDeclaration | ts.ParameterDeclaration): void => {
    const bound = new Set<string>();
    bindingNames(declaration.name, bound);
    for (const name of bound) {
      if (hides(declaration, name, types, sourceFile)) names.add(name);
    }
  };
  if (ts.isFunctionLike(scope)) {
    for (const parameter of scope.parameters) addVariable(parameter);
  }
  if ((ts.isForStatement(scope) || ts.isForOfStatement(scope) || ts.isForInStatement(scope)) &&
      scope.initializer !== undefined && ts.isVariableDeclarationList(scope.initializer)) {
    for (const declaration of scope.initializer.declarations) addVariable(declaration);
  }
  if (ts.isCatchClause(scope) && scope.variableDeclaration !== undefined) {
    addVariable(scope.variableDeclaration);
  }
  if (ts.isSourceFile(scope) || ts.isBlock(scope) || ts.isModuleBlock(scope) || ts.isCaseClause(scope)) {
    for (const statement of scope.statements) {
      const ambient = ts.canHaveModifiers(statement) &&
        ts.getModifiers(statement)?.some((m) => m.kind === ts.SyntaxKind.DeclareKeyword);
      if (ambient) continue;
      if (ts.isVariableStatement(statement)) {
        for (const declaration of statement.declarationList.declarations) addVariable(declaration);
      } else if (
        (ts.isFunctionDeclaration(statement) || ts.isClassDeclaration(statement) ||
          ts.isEnumDeclaration(statement)) && statement.name !== undefined
      ) {
        names.add(statement.name.text);
      } else if (ts.isImportDeclaration(statement) && statement.importClause !== undefined) {
        const clause = statement.importClause;
        if (clause.name !== undefined) names.add(clause.name.text);
        const bindings = clause.namedBindings;
        if (bindings !== undefined && ts.isNamespaceImport(bindings)) names.add(bindings.name.text);
        if (bindings !== undefined && ts.isNamedImports(bindings)) {
          for (const element of bindings.elements) names.add(element.name.text);
        }
      }
    }
  }
  return names;
}

/** `typeof x`, `x === y`, `!x`, `if (x)`: the value is tested, not used. */
function isProbe(node: ts.Node): boolean {
  const parent = node.parent;
  if (ts.isTypeOfExpression(parent) || ts.isPrefixUnaryExpression(parent)) return true;
  if (ts.isVoidExpression(parent) || ts.isExpressionStatement(parent)) return true;
  if (ts.isIfStatement(parent) || ts.isWhileStatement(parent)) return parent.expression === node;
  if (ts.isConditionalExpression(parent)) return parent.condition === node;
  if (ts.isBinaryExpression(parent)) {
    const op = parent.operatorToken.kind;
    if (op === ts.SyntaxKind.AmpersandAmpersandToken) return parent.left === node;
    if (op === ts.SyntaxKind.InKeyword) return parent.right === node;
    return (
      op === ts.SyntaxKind.EqualsEqualsToken ||
      op === ts.SyntaxKind.EqualsEqualsEqualsToken ||
      op === ts.SyntaxKind.ExclamationEqualsToken ||
      op === ts.SyntaxKind.ExclamationEqualsEqualsToken ||
      op === ts.SyntaxKind.InstanceOfKeyword
    );
  }
  return false;
}

/** The object pattern that takes `node` apart, if one does. */
function destructuringOf(node: ts.Node): ts.ObjectBindingPattern | ts.ObjectLiteralExpression | null {
  const parent = node.parent;
  if ((ts.isVariableDeclaration(parent) || ts.isParameter(parent)) && parent.initializer === node) {
    return ts.isObjectBindingPattern(parent.name) ? parent.name : null;
  }
  if (ts.isBinaryExpression(parent) && parent.right === node &&
      parent.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
    const left = unwrap(parent.left);
    return ts.isObjectLiteralExpression(left) ? left : null;
  }
  return null;
}

/** The keys an object pattern reads; null stands for a rest or computed key. */
function patternKeys(pattern: ts.ObjectBindingPattern | ts.ObjectLiteralExpression): (string | null)[] {
  const keyText = (key: ts.Node): string | null =>
    ts.isIdentifier(key) || isLiteral(key) ? key.text : null;
  if (ts.isObjectBindingPattern(pattern)) {
    return pattern.elements.map((element) => {
      if (element.dotDotDotToken !== undefined) return null;
      return keyText(element.propertyName ?? element.name);
    });
  }
  return pattern.properties.map((property) =>
    property.name !== undefined && !ts.isSpreadAssignment(property) ? keyText(property.name) : null,
  );
}

/** Every name a scope declares, with the node that declares it. */
function scopeDeclarations(scope: ts.Node): ReadonlyMap<string, ts.Node> {
  const names = new Map<string, ts.Node>();
  const bind = (declaration: ts.VariableDeclaration | ts.ParameterDeclaration): void => {
    const bound = new Set<string>();
    bindingNames(declaration.name, bound);
    for (const name of bound) names.set(name, declaration);
  };
  if (ts.isFunctionLike(scope)) {
    for (const parameter of scope.parameters) bind(parameter);
    if (ts.isFunctionExpression(scope) && scope.name !== undefined) names.set(scope.name.text, scope);
  }
  if ((ts.isForStatement(scope) || ts.isForOfStatement(scope) || ts.isForInStatement(scope)) &&
      scope.initializer !== undefined && ts.isVariableDeclarationList(scope.initializer)) {
    for (const declaration of scope.initializer.declarations) bind(declaration);
  }
  if (ts.isCatchClause(scope) && scope.variableDeclaration !== undefined) bind(scope.variableDeclaration);
  const statements: ts.Statement[] = [];
  if (ts.isSourceFile(scope) || ts.isBlock(scope) || ts.isModuleBlock(scope) || ts.isCaseClause(scope) ||
      ts.isDefaultClause(scope)) {
    for (const statement of scope.statements) statements.push(statement);
  }
  if (ts.isCaseBlock(scope)) {
    for (const clause of scope.clauses) for (const statement of clause.statements) statements.push(statement);
  }
  for (const statement of statements) {
    if (ts.isVariableStatement(statement)) {
      for (const declaration of statement.declarationList.declarations) bind(declaration);
    } else if ((ts.isFunctionDeclaration(statement) || ts.isClassDeclaration(statement) ||
        ts.isEnumDeclaration(statement)) && statement.name !== undefined) {
      names.set(statement.name.text, statement);
    } else if (ts.isImportDeclaration(statement) && statement.importClause !== undefined) {
      const clause = statement.importClause;
      if (clause.name !== undefined) names.set(clause.name.text, clause);
      const bindings = clause.namedBindings;
      if (bindings !== undefined && ts.isNamespaceImport(bindings)) names.set(bindings.name.text, bindings);
      if (bindings !== undefined && ts.isNamedImports(bindings)) {
        for (const element of bindings.elements) names.set(element.name.text, element);
      }
    }
  }
  return names;
}

// ── The scan ───────────────────────────────────────────────────────────────

/** Where a chain of member accesses has got to. */
type State = string;

class DeviceScan {
  private readonly findings: DeviceFinding[] = [];
  private readonly seen = new Set<string>();
  private readonly scopes = new Map<ts.Node, ReadonlySet<string>>();
  /** Local names bound to `child_process` itself. */
  private readonly processModules = new Set<string>();
  /** Local names bound to one of its functions. */
  private readonly processFunctions = new Map<string, string>();
  private readonly mediaNames = new Set<string>();
  /** Local names for `createRequire`, and the loaders it made. */
  private readonly factories = new Set<string>(["createRequire"]);
  private readonly loaders = new Set<string>();
  /** Names assigned after declaration, or declared with `var`. */
  private readonly mutable = new Set<string>();
  private readonly declarations = new Map<ts.Node, ReadonlyMap<string, ts.Node>>();
  private readonly types: TypeVerdicts;
  private exports: ReadonlySet<string> | null = null;
  /** Does this file name child_process anywhere? */
  private usesProcess = false;

  constructor(
    private readonly sourceFile: ts.SourceFile,
    private readonly file: string,
  ) {
    this.types = new TypeVerdicts(sourceFile);
  }

  private add(node: ts.Node, capability: string | null, why?: string): void {
    const at = this.sourceFile.getLineAndCharacterOfPosition(node.getStart(this.sourceFile));
    const key = `${at.line}:${at.character}:${capability ?? "?"}`;
    if (this.seen.has(key)) return;
    this.seen.add(key);
    const text = why ?? node.getText(this.sourceFile);
    this.findings.push({
      capability,
      file: this.file,
      line: at.line + 1,
      col: at.character + 1,
      evidence: printableEvidence(text),
    });
  }

  private addAll(node: ts.Node, pairs: Pairs): void {
    for (const pair of pairs) this.add(node, pair);
  }

  private shadowed(node: ts.Node, name: string): boolean {
    for (let scope: ts.Node | undefined = node.parent; scope !== undefined; scope = scope.parent) {
      let names = this.scopes.get(scope);
      if (names === undefined) {
        names = declaredIn(scope, this.types, this.sourceFile);
        this.scopes.set(scope, names);
      }
      if (names.has(name)) return true;
    }
    return false;
  }

  /** Every runtime node: types and ambient declarations reach nothing. */
  private runtimeNodes(): ts.Node[] {
    const nodes: ts.Node[] = [];
    const stack: ts.Node[] = [this.sourceFile];
    while (stack.length > 0) {
      if (nodes.length >= MAX_NODES) {
        this.add(this.sourceFile, null, "file too large to inspect for device access");
        break;
      }
      const node = stack.pop() as ts.Node;
      nodes.push(node);
      const children: ts.Node[] = [];
      ts.forEachChild(node, (child) => {
        if (ts.isInterfaceDeclaration(child) || ts.isTypeAliasDeclaration(child)) return;
        // `extends X` is a runtime value even though TypeScript files it as a type.
        const heritage = ts.isExpressionWithTypeArguments(child) &&
          ts.isHeritageClause(node) && node.token === ts.SyntaxKind.ExtendsKeyword;
        if (ts.isTypeNode(child) && !heritage) return;
        children.push(child);
      });
      for (let i = children.length - 1; i >= 0; i--) stack.push(children[i]);
    }
    return nodes;
  }

  /** Is this `require(..)` / `import(..)` of child_process, awaited or not? */
  private loadsProcess(expression: ts.Expression): boolean {
    let value = unwrap(expression);
    if (ts.isAwaitExpression(value)) value = unwrap(value.expression);
    return (
      ts.isCallExpression(value) &&
      isProcessSpecifier(value.arguments[0]) &&
      (value.expression.kind === ts.SyntaxKind.ImportKeyword ||
        this.isLoader(value.expression))
    );
  }

  /** `require`, or a function `createRequire` made. */
  private isLoader(callee: ts.Expression): boolean {
    const target = unwrap(callee);
    if (ts.isCallExpression(target)) return this.factories.has(calleeName(target.expression) ?? "");
    const name = calleeName(target);
    return name === "require" || (ts.isIdentifier(target) && this.loaders.has(target.text));
  }

  /** Learn the loaders and reassigned names before anything relies on them. */
  private collectLoader(node: ts.Node): void {
    this.takenFactory(node);
    if (ts.isImportSpecifier(node) && node.propertyName?.text === "createRequire") {
      this.factories.add(node.name.text);
    }
    let target: ts.Node | undefined;
    let value: ts.Expression | undefined;
    if (ts.isVariableDeclaration(node)) {
      [target, value] = [node.name, node.initializer];
    } else if (ts.isBinaryExpression(node) && node.operatorToken.kind >= ts.SyntaxKind.FirstAssignment &&
        node.operatorToken.kind <= ts.SyntaxKind.LastAssignment) {
      [target, value] = [unwrap(node.left), node.right];
      if (ts.isIdentifier(target)) this.mutable.add(target.text);
    }
    if (ts.isVariableDeclarationList(node) && (node.flags & ts.NodeFlags.BlockScoped) === 0) {
      for (const declaration of node.declarations) bindingNames(declaration.name, this.mutable);
    }
    if (target !== undefined && value !== undefined && ts.isIdentifier(target)) {
      const made = unwrap(value);
      if (ts.isCallExpression(made) && this.factories.has(calleeName(made.expression) ?? "")) {
        this.loaders.add(target.text);
      }
    }
  }

  /**
   * `createRequire` is followed only from an import. Taken as a property,
   * destructured or re-exported, the loaders it makes are lost to us.
   */
  private takenFactory(node: ts.Node): void {
    let key: ts.Node | undefined;
    if (ts.isPropertyAccessExpression(node) || ts.isElementAccessExpression(node)) {
      if (memberName(node) === "createRequire") this.add(node, null);
    } else if (ts.isBindingElement(node)) {
      key = node.propertyName ?? node.name;
    } else if (ts.isExportSpecifier(node)) {
      key = node.propertyName ?? node.name;
    } else if ((ts.isPropertyAssignment(node) || ts.isShorthandPropertyAssignment(node)) &&
        ts.isBinaryExpression(node.parent.parent) && node.parent.parent.left === node.parent) {
      key = node.name;
    }
    if (key !== undefined && (ts.isIdentifier(key) || isLiteral(key)) && key.text === "createRequire") {
      this.add(node, null);
    }
  }

  /** Is this the callee of a call, however it is wrapped? */
  private isCalled(node: ts.Node): boolean {
    let current = node;
    while (isWrapper(current.parent)) current = current.parent;
    return ts.isCallExpression(current.parent) && current.parent.expression === current;
  }

  /** Bind the names a pattern or identifier takes from child_process. */
  private bindProcess(target: ts.Node): void {
    if (ts.isIdentifier(target)) {
      this.processModules.add(target.text);
      return;
    }
    if (ts.isObjectBindingPattern(target)) {
      for (const element of target.elements) {
        const from = element.propertyName;
        // A rest or computed key can carry any function away.
        if (element.dotDotDotToken !== undefined || !ts.isIdentifier(element.name) ||
            (from !== undefined && ts.isComputedPropertyName(from))) {
          this.add(element, null);
        }
        if (!ts.isIdentifier(element.name)) continue;
        const member = from !== undefined && ts.isIdentifier(from) ? from : element.name;
        this.processFunctions.set(element.name.text, member.text);
      }
    }
  }

  /** Record what `child_process` and media-element names are bound to. */
  private collectBinding(node: ts.Node): void {
    // Any mention at all switches on the backstop for unattributed calls.
    if (isProcessSpecifier(node)) this.usesProcess = true;
    if (ts.isImportDeclaration(node) && isProcessSpecifier(node.moduleSpecifier) && node.importClause) {
      const clause = node.importClause;
      if (clause.name !== undefined) this.processModules.add(clause.name.text);
      const bindings = clause.namedBindings;
      if (bindings !== undefined && ts.isNamespaceImport(bindings)) {
        this.processModules.add(bindings.name.text);
      } else if (bindings !== undefined) {
        for (const element of bindings.elements) {
          this.processFunctions.set(element.name.text, (element.propertyName ?? element.name).text);
        }
      }
    }
    if (ts.isImportEqualsDeclaration(node) && ts.isExternalModuleReference(node.moduleReference) &&
        isProcessSpecifier(node.moduleReference.expression)) {
      this.processModules.add(node.name.text);
      // `export import cp = require(..)` hands the module to other files.
      if (isExported(node)) this.add(node, null);
    }
    // `export * from "child_process"`: other files get it under our name.
    if (ts.isExportDeclaration(node) && isProcessSpecifier(node.moduleSpecifier)) {
      this.add(node, null);
    }
    if (ts.isVariableDeclaration(node) && node.initializer !== undefined &&
        this.loadsProcess(node.initializer)) {
      this.bindProcess(node.name);
    }
    if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
        this.loadsProcess(node.right)) {
      this.bindProcess(unwrap(node.left));
    }
    // `import("child_process").then((cp) => ..)`
    if (ts.isCallExpression(node) && ts.isPropertyAccessExpression(node.expression) &&
        node.expression.name.text === "then" && this.loadsProcess(node.expression.expression)) {
      const callback = node.arguments[0];
      if (callback !== undefined && (ts.isArrowFunction(callback) || ts.isFunctionExpression(callback))) {
        const parameter = callback.parameters[0];
        if (parameter !== undefined) this.bindProcess(parameter.name);
      }
    }
    if ((ts.isVariableDeclaration(node) || ts.isParameter(node) || ts.isPropertyDeclaration(node)) &&
        ts.isIdentifier(node.name)) {
      const type = node.type?.getText(this.sourceFile) ?? "";
      const value = node.initializer?.getText(this.sourceFile) ?? "";
      const media = [...MEDIA_TYPES].some((t) => type.includes(t) || value.includes(t)) ||
        LOOKUPS.some((lookup) => value.includes(lookup)) ||
        value.startsWith("new Audio(") ||
        value.includes("createElement('audio'") || value.includes('createElement("audio"') ||
        value.includes("createElement('video'") || value.includes('createElement("video"');
      if (media) this.mediaNames.add(node.name.text);
    }
  }

  run(): DeviceFinding[] {
    const nodes = this.runtimeNodes();
    for (const node of nodes) this.collectLoader(node);
    for (const node of nodes) this.collectBinding(node);
    for (const node of nodes) {
      if (ts.isIdentifier(node)) this.identifier(node);
      else if (ts.isPropertyAccessExpression(node) || ts.isElementAccessExpression(node)) this.access(node);
      else if (ts.isCallExpression(node)) this.call(node);
      else if (ts.isNewExpression(node)) this.construct(node);
      if (ts.isJsxOpeningElement(node) || ts.isJsxSelfClosingElement(node)) {
        const tag = node.tagName.getText(this.sourceFile);
        if (tag === "audio" || tag === "video") this.add(node, "audio:write", `<${tag}>`);
      }
    }
    return this.findings.sort(
      (a, b) => a.line - b.line || a.col - b.col || String(a.capability).localeCompare(String(b.capability)),
    );
  }

  // ── Host objects ─────────────────────────────────────────────────────────

  private identifier(node: ts.Identifier): void {
    const name = node.text;
    if (!isValueReference(node)) return;
    // Any use of `eval`: called, aliased or `(0, eval)(..)`.
    if (name === "eval" && !this.shadowed(node, name)) this.add(node.parent, null);
    // Any use of `Function` too; `x instanceof Function` only tests it.
    if (name === "Function" && !isProbe(node) && !this.shadowed(node, name)) this.add(node.parent, null);
    if (name === "require" || this.loaders.has(name)) this.loaderReference(node);
    // `const mk = createRequire`, `createRequire.call(..)`.
    if (this.factories.has(name) && !this.isCalled(node) && !isProbe(node) &&
        !ts.isImportSpecifier(node.parent)) {
      this.add(node, null);
    }
    if (this.processModules.has(name) || this.processFunctions.has(name)) {
      this.processReference(node);
      return;
    }
    let state: State | null = null;
    if (GLOBAL_NAMES.has(name)) state = "global";
    else if (name === "navigator" || name === "document") state = name;
    else if (DEVICE_GLOBALS.has(name) || STORAGE_GLOBALS.has(name)) state = name;
    else if (name === "HTMLMediaElement") state = name;
    if (state === null || this.shadowed(node, name)) return;
    this.follow(node, state);
  }

  /** A loader handed on can load anything, anywhere. */
  private loaderReference(node: ts.Identifier): void {
    let current: ts.Node = node;
    while (isWrapper(current.parent)) current = current.parent;
    const parent = current.parent;
    if (ts.isCallExpression(parent) && parent.expression === current) return;
    if (ts.isPropertyAccessExpression(parent) && parent.expression === current) return;
    if (ts.isBinaryExpression(parent) && parent.left === current) return;
    if (!isProbe(current)) this.add(node, null, `${node.text} is passed on as a value`);
  }

  /** `deps.navigator` or `win.AudioContext`: a host reached through a holder. */
  private access(node: ts.PropertyAccessExpression | ts.ElementAccessExpression): void {
    const member = memberName(node);
    this.processAccess(node, member);
    // `require.call(null, name)` hides what is being loaded.
    if ((member === null || INDIRECT.has(member)) && this.isLoader(unwrap(node.expression))) {
      this.add(node, null);
    }
    if (member === "constructor") {
      const parent = node.parent;
      const reached = (ts.isPropertyAccessExpression(parent) || ts.isElementAccessExpression(parent)) &&
        !INDIRECT.has(memberName(parent) ?? "");
      const used = reached ||
        ((ts.isCallExpression(parent) || ts.isNewExpression(parent)) && parent.expression === node);
      // Aliased, the constructor of a function is `Function`.
      if (!used && !isProbe(node)) this.add(node, null);
    }
    if (member === "showNotification") this.addAll(node, NOTIFY);
    if (member === "execCommand" || member === "getContext") {
      const parent = node.parent;
      const called = ts.isCallExpression(parent) && parent.expression === node;
      if (!called && !isProbe(node)) this.add(node, null);
    }
    if (member === null || (member !== "navigator" && !ANY_RECEIVER_GLOBALS.has(member))) return;
    const holder = unwrap(node.expression);
    // Chains that start at a global are followed from that identifier.
    if (ts.isIdentifier(holder) && (GLOBAL_NAMES.has(holder.text) || holder.text === "document") &&
        !this.shadowed(holder, holder.text)) {
      return;
    }
    this.follow(node, member);
  }

  /** Members of `child_process`, however the module was reached. */
  private processAccess(
    node: ts.PropertyAccessExpression | ts.ElementAccessExpression,
    member: string | null,
  ): void {
    // No load anywhere in the file: nothing to walk a chain looking for.
    if (!this.usesProcess) return;
    const root = chainRoot(node);
    const loaded = this.loadsProcess(root);
    if (!loaded && !(ts.isIdentifier(root) && this.processModules.has(root.text))) return;
    const called = ts.isCallExpression(node.parent) && node.parent.expression === node;
    if (member === null) this.add(node, null);
    else if (loaded && SPAWN_NAMES.has(member) && !called) this.add(node, null);
  }

  /** A fresh `require("child_process")` must be bound, or a member of it used. */
  private processLoad(node: ts.CallExpression): void {
    if (!this.loadsProcess(node)) return;
    let current: ts.Node = node;
    while (isWrapper(current.parent) || ts.isAwaitExpression(current.parent)) current = current.parent;
    const parent = current.parent;
    if (ts.isExpressionStatement(parent)) return;
    if (ts.isVariableDeclaration(parent)) {
      // `export const cp = require(..)`: the importing file cannot tell.
      const statement = parent.parent.parent;
      if (ts.isVariableStatement(statement) && isExported(statement)) this.add(node, null);
      return;
    }
    if (ts.isBinaryExpression(parent) && parent.right === current &&
        parent.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
      const target = unwrap(parent.left);
      if (ts.isIdentifier(target)) {
        // `export let cp; cp = require(..)` exports the module all the same.
        if (this.exportedNames().has(target.text)) this.add(node, null);
        return;
      }
    }
    if (ts.isElementAccessExpression(parent) && parent.expression === current) return;
    if (ts.isPropertyAccessExpression(parent) && parent.expression === current) {
      if (parent.name.text !== "then") return;
      const call = parent.parent;
      const callback = ts.isCallExpression(call) ? call.arguments[0] : undefined;
      if (callback !== undefined && (ts.isArrowFunction(callback) || ts.isFunctionExpression(callback))) return;
    }
    this.add(node, null);
  }

  /** Names this file declares with `export`, or exports by name. Read once. */
  private exportedNames(): ReadonlySet<string> {
    if (this.exports !== null) return this.exports;
    const names = new Set<string>();
    const stack: ts.Node[] = [...this.sourceFile.statements];
    while (stack.length > 0) {
      const statement = stack.pop() as ts.Node;
      if (ts.isVariableStatement(statement) && isExported(statement)) {
        for (const declaration of statement.declarationList.declarations) {
          bindingNames(declaration.name, names);
        }
      } else if (ts.isExportDeclaration(statement) && statement.moduleSpecifier === undefined &&
          statement.exportClause !== undefined && ts.isNamedExports(statement.exportClause)) {
        for (const element of statement.exportClause.elements) {
          names.add((element.propertyName ?? element.name).text);
        }
      } else if (ts.isExportAssignment(statement) && ts.isIdentifier(statement.expression)) {
        names.add(statement.expression.text);
      }
    }
    this.exports = names;
    return names;
  }

  /** One step along a chain; null when the member leads nowhere of interest. */
  private step(state: State, member: string): State | null {
    if (state === "global") {
      // `frames[0]` is another window.
      if (GLOBAL_NAMES.has(member) || /^[0-9]+$/.test(member)) return "global";
      if (member === "Function" || member === "eval") return "generated";
      if (member === "navigator" || member === "document" || member === "HTMLMediaElement") return member;
      return DEVICE_GLOBALS.has(member) || STORAGE_GLOBALS.has(member) ? member : null;
    }
    if (state === "document") return member === "defaultView" ? "global" : null;
    if (state === "navigator") return NAVIGATOR_DEVICES.has(member) ? `navigator.${member}` : null;
    return null;
  }

  private follow(start: ts.Expression, initial: State): void {
    let node: ts.Node = start;
    let state = initial;
    for (let steps = 0; steps < MAX_CHAIN; steps++) {
      while (isWrapper(node.parent)) node = node.parent;
      const parent: ts.Node = node.parent;
      const access =
        (ts.isPropertyAccessExpression(parent) || ts.isElementAccessExpression(parent)) &&
        parent.expression === node
          ? parent
          : null;

      if (state === "generated") {
        if (!isProbe(node)) this.add(node, null);
        return;
      }

      // Devices that are reached the moment they are named.
      const device = DEVICE_GLOBALS.get(state);
      if (device !== undefined) {
        this.addAll(node, device);
        return;
      }
      if (state.startsWith("navigator.") && state !== "navigator.clipboard") {
        this.addAll(node, NAVIGATOR_DEVICES.get(state.slice("navigator.".length)) as Pairs);
        return;
      }

      if (access === null) {
        this.used(node, state);
        return;
      }
      const member = memberName(access);
      if (state === "navigator.clipboard") {
        if (member === null) {
          this.addAll(access, CLIP_BOTH);
          this.add(access, null);
        } else if (member.startsWith("read")) {
          this.addAll(access, CLIP_READ);
        } else if (member.startsWith("write")) {
          this.addAll(access, CLIP_WRITE);
        } else {
          this.addAll(access, CLIP_BOTH);
        }
        return;
      }
      if (STORAGE_GLOBALS.has(state)) {
        if (member !== null && STORAGE_READS.has(member)) this.addAll(access, STORE_READ);
        else if (member !== null && STORAGE_WRITES.has(member)) this.addAll(access, STORE_WRITE);
        else this.addAll(access, STORE_BOTH);
        return;
      }
      if (state === "HTMLMediaElement") {
        if (member === "prototype" || member === "play") this.addAll(access, AUDIO);
        return;
      }
      if (member === null) {
        this.add(access, null);
        return;
      }
      const next = this.step(state, member);
      if (next === null) return;
      node = access;
      state = next;
    }
    this.add(node, null);
  }

  /** The chain ends here: the object itself is tested, taken apart or passed on. */
  private used(node: ts.Node, state: State): void {
    const pattern = destructuringOf(node);
    if (pattern !== null) {
      this.destructured(node, state, pattern);
      return;
    }
    if (isProbe(node)) return;
    if (state === "global" || state === "navigator") {
      this.add(node, null, `${node.getText(this.sourceFile)} is passed on as a value`);
    } else if (state === "navigator.clipboard") {
      this.addAll(node, CLIP_BOTH);
      this.add(node, null);
    } else if (STORAGE_GLOBALS.has(state)) {
      this.addAll(node, STORE_BOTH);
    }
  }

  /**
   * `const { clipboard } = navigator` is the same access as the dotted form,
   * but binds the host object to a local we do not follow: also UNRESOLVED.
   */
  private destructured(
    node: ts.Node,
    state: State,
    pattern: ts.ObjectBindingPattern | ts.ObjectLiteralExpression,
  ): void {
    for (const key of patternKeys(pattern)) {
      if (STORAGE_GLOBALS.has(state)) {
        this.addAll(node, STORE_BOTH);
        continue;
      }
      if (key === null) {
        this.add(node, null);
        continue;
      }
      if (state === "navigator.clipboard") {
        this.addAll(node, key.startsWith("read") ? CLIP_READ : key.startsWith("write") ? CLIP_WRITE : CLIP_BOTH);
        continue;
      }
      const next = this.step(state, key);
      if (next === null) continue;
      if (next.startsWith("navigator.")) {
        this.addAll(node, NAVIGATOR_DEVICES.get(next.slice("navigator.".length)) as Pairs);
      }
      const pairs = DEVICE_GLOBALS.get(next) ?? (STORAGE_GLOBALS.has(next) ? STORE_BOTH : []);
      this.addAll(node, pairs);
      this.add(node, null);
    }
  }

  private construct(node: ts.NewExpression): void {
    const name = calleeName(node.expression);
    if (name === "Function") this.add(node, null);
    if (name === "constructor") this.constructorCall(node);
  }

  /** `x.constructor("..")` compiles text when `x` is a function. */
  private constructorCall(node: ts.CallExpression | ts.NewExpression): void {
    const inert = (node.arguments ?? []).every((argument) => {
      const value = unwrap(argument);
      return ts.isNumericLiteral(value) || value.kind === ts.SyntaxKind.TrueKeyword ||
        value.kind === ts.SyntaxKind.FalseKeyword || value.kind === ts.SyntaxKind.NullKeyword;
    });
    if (!inert) this.add(node, null);
  }

  // ── Calls ────────────────────────────────────────────────────────────────

  private call(node: ts.CallExpression): void {
    const expression = unwrap(node.expression);
    const name = calleeName(expression);
    const first = node.arguments[0] === undefined ? undefined : unwrap(node.arguments[0]);

    if (this.runsText(expression, name, first)) this.add(node, null);
    if (name === "constructor") this.constructorCall(node);
    this.processLoad(node);
    if (node.expression.kind === ts.SyntaxKind.ImportKeyword || this.isLoader(node.expression)) {
      if (first !== undefined && !isLiteral(first)) this.add(node, null, "module name computed at run time");
      return;
    }
    const onObject = ts.isPropertyAccessExpression(expression) || ts.isElementAccessExpression(expression);
    if (onObject && name === "execCommand" && first !== undefined) {
      const command = isLiteral(first) ? first.text.toLowerCase() : null;
      if (command === null) this.add(node, null);
      else if (command === "copy" || command === "cut") this.addAll(node, CLIP_WRITE);
      else if (command === "paste") this.addAll(node, CLIP_READ);
    }
    if (onObject && name === "getContext" && first !== undefined) {
      if (!isLiteral(first)) this.add(node, null);
      else if (GPU_CONTEXTS.has(first.text)) this.addAll(node, GPU);
    }
    if (name === "createElement" || name === "createElementNS") {
      const tag = node.arguments[name === "createElement" ? 0 : 1];
      if (isLiteral(tag) && (tag.text.toLowerCase() === "audio" || tag.text.toLowerCase() === "video")) {
        this.addAll(node, AUDIO);
      }
    }
    if (name === "play" && ts.isPropertyAccessExpression(expression) && this.isMedia(expression.expression)) {
      this.addAll(node, AUDIO);
    }
    this.launch(node, expression, name, first);
  }

  /**
   * Is this `eval`, `Function(..)`, or a timer given something that is not
   * provably a function? Whatever text does, no analyzer of this file sees it.
   */
  private runsText(expression: ts.Expression, name: string | null, first: ts.Expression | undefined): boolean {
    if (name === null) return false;
    if (!ts.isIdentifier(expression)) {
      const access = expression as ts.PropertyAccessExpression;
      const holder = unwrap(access.expression);
      if (!ts.isIdentifier(holder) || !GLOBAL_NAMES.has(holder.text)) return false;
    }
    // A direct `eval(..)` is reported by `identifier`, with its other uses.
    if (name === "eval") return !ts.isIdentifier(expression);
    if (name === "Function") return true;
    if (name !== "setTimeout" && name !== "setInterval") return false;
    return first !== undefined && !this.isFunction(first);
  }

  /**
   * A function written here, bound here by `const` or `function`, made by
   * `.bind(..)`, or handed over by `new Promise`. A type annotation is not
   * proof.
   */
  private isFunction(node: ts.Expression): boolean {
    if (ts.isArrowFunction(node) || ts.isFunctionExpression(node)) return true;
    if (ts.isCallExpression(node)) {
      return ts.isPropertyAccessExpression(node.expression) && node.expression.name.text === "bind";
    }
    if (!ts.isIdentifier(node) || this.mutable.has(node.text)) return false;
    const declaration = this.declarationOf(node);
    if (declaration === null) return false;
    if (ts.isFunctionDeclaration(declaration)) return true;
    if (ts.isVariableDeclaration(declaration)) {
      const value = declaration.initializer === undefined ? undefined : unwrap(declaration.initializer);
      return value !== undefined && ts.isIdentifier(declaration.name) &&
        (ts.isArrowFunction(value) || ts.isFunctionExpression(value));
    }
    if (!ts.isParameter(declaration) || declaration.initializer !== undefined) return false;
    const executor = declaration.parent;
    const made = executor.parent;
    return ts.isNewExpression(made) && calleeName(made.expression) === "Promise" &&
      made.arguments?.[0] === executor;
  }

  /** The nearest declaration of this name in an enclosing scope. */
  private declarationOf(node: ts.Identifier): ts.Node | null {
    for (let scope: ts.Node | undefined = node.parent; scope !== undefined; scope = scope.parent) {
      let names = this.declarations.get(scope);
      if (names === undefined) {
        names = scopeDeclarations(scope);
        this.declarations.set(scope, names);
      }
      const found = names.get(node.text);
      if (found !== undefined) return found;
    }
    return null;
  }

  /** `.play()` is a common method name, so the receiver must look like media. */
  private isMedia(receiver: ts.Expression): boolean {
    const text = receiver.getText(this.sourceFile);
    if ([...MEDIA_TYPES].some((t) => text.includes(t))) return true;
    // An element looked up in the document may be an <audio> or <video>.
    if (LOOKUPS.some((lookup) => text.includes(lookup))) return true;
    const parts = text.split("?").join("").split("!").join("").split(".");
    return parts.some((indexed) => {
      const part = indexed.split("[")[0];
      const lower = part.toLowerCase();
      return (
        this.mediaNames.has(part) ||
        lower.startsWith("audio") || lower.startsWith("video") ||
        part.endsWith("Audio") || part.endsWith("Video") || lower.startsWith("media")
      );
    });
  }

  // ── Child processes ──────────────────────────────────────────────────────

  /** `const run = spawn`, `promisify(execFile)`: the program is chosen elsewhere. */
  private processReference(node: ts.Identifier): void {
    let current: ts.Node = node;
    while (isWrapper(current.parent)) current = current.parent;
    const parent = current.parent;
    if (ts.isCallExpression(parent) && parent.expression === current) return;
    // `cp = require("child_process")` writes the name; it does not pass it on.
    if (ts.isBinaryExpression(parent) && parent.left === current &&
        parent.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
      return;
    }
    if (this.processModules.has(node.text)) {
      if (ts.isPropertyAccessExpression(parent) || ts.isElementAccessExpression(parent)) {
        const member = memberName(parent);
        const called = ts.isCallExpression(parent.parent) && parent.parent.expression === parent;
        if (member === null || (SPAWN_NAMES.has(member) && !called)) this.add(parent, null);
        return;
      }
    } else if (!SPAWN_NAMES.has(this.processFunctions.get(node.text) as string)) {
      return;
    }
    if (!isProbe(current)) this.add(node, null, `${node.text} is passed on as a value`);
  }

  private launch(
    node: ts.CallExpression,
    expression: ts.Expression,
    name: string | null,
    first: ts.Expression | undefined,
  ): void {
    if (name === null) return;
    let member = name;
    let known = false;
    if (ts.isIdentifier(expression)) {
      const imported = this.processFunctions.get(name);
      if (imported !== undefined) {
        member = imported;
        known = true;
      }
    } else if (ts.isPropertyAccessExpression(expression) || ts.isElementAccessExpression(expression)) {
      const holder = unwrap(expression.expression).getText(this.sourceFile);
      known = this.processModules.has(holder) || holder.includes("child_process");
    }
    if (!SPAWN_NAMES.has(member)) return;
    // Backstop: in a file that loads child_process, a spawn-named call we
    // could not attribute may still be it.
    if (!known && this.usesProcess && !this.isRegexCall(expression)) this.add(node, null);
    // `regex.exec(..)` is not a process: outside child_process, only the names
    // nothing else uses, and only as a bare or literal-program call.
    if (!known && member === "exec") return;
    const program = first !== undefined && isLiteral(first) ? first.text : null;
    if (program === null) {
      const bare = ts.isIdentifier(expression) && member !== "spawn" && member !== "fork" &&
        !this.shadowed(node, name);
      if (known || bare) this.add(node, null, "program name chosen at run time");
      return;
    }
    if (SHELL_SPAWNS.has(member)) {
      this.add(node, null, `${member} runs a shell string`);
      return;
    }
    let args: string[] | null = [];
    const list = node.arguments[1] === undefined ? undefined : unwrap(node.arguments[1]);
    if (list !== undefined && ts.isArrayLiteralExpression(list)) {
      args = list.elements.every(isLiteral) ? list.elements.map((e) => (e as ts.StringLiteral).text) : null;
    } else if (list !== undefined && !ts.isObjectLiteralExpression(list)) {
      args = null;
    }
    const verdict = helperProgram(program, args);
    this.addAll(node, verdict.pairs);
    if (verdict.opaque) this.add(node, null, `${program} runs a script or a shell`);
    if (known && !this.argumentsProven(node, member)) {
      this.add(node, null, `${member} arguments or options may ask for a shell`);
    }
  }

  private isRegexCall(expression: ts.Expression): boolean {
    return (
      ts.isPropertyAccessExpression(expression) &&
      ts.isRegularExpressionLiteral(unwrap(expression.expression))
    );
  }

  /**
   * Is every argument after the program written out here? Only an inline
   * literal list or object, an inline callback, and the fourth argument of
   * `execFile` (always the callback) are believed. A name is never looked up:
   * it may be shadowed, reassigned or changed after it was built.
   */
  private argumentsProven(node: ts.CallExpression, member: string): boolean {
    return node.arguments.slice(1).every((argument, index) => {
      if (ts.isSpreadElement(argument)) return false;
      const value = unwrap(argument);
      if (ts.isArrowFunction(value) || ts.isFunctionExpression(value)) return true;
      if (index === 2 && member.startsWith("execFile")) return true;
      return isConstant(value);
    });
  }
}

/** The finding for a file the device pass could not read at all. */
export function unscannedFile(file: string, reason: string): DeviceFinding {
  return { capability: null, file, line: 1, col: 1, evidence: printableEvidence(`file not inspected: ${reason}`) };
}

/** Every device finding in one parsed source file. */
export function scanDevices(sourceFile: ts.SourceFile, file: string): DeviceFinding[] {
  return new DeviceScan(sourceFile, file).run();
}
