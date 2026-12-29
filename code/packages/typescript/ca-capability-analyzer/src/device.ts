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
const MAX_CHAIN = 256;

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

/** Names of the global object itself. */
const GLOBAL_NAMES: ReadonlySet<string> = new Set(["window", "globalThis", "self"]);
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
const MEDIA_TYPES: ReadonlySet<string> = new Set([
  "HTMLMediaElement",
  "HTMLAudioElement",
  "HTMLVideoElement",
]);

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
const SHELL_SPAWNS: ReadonlySet<string> = new Set(["exec", "execSync"]);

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
  if (ts.isImportSpecifier(parent) || ts.isExportSpecifier(parent)) return false;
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

/**
 * Does this declaration make `name` something other than the host's global?
 * A parameter or variable typed as the host object is an injected host, which
 * still reaches the device; and an untyped `navigator` is assumed to be one.
 */
function hides(declaration: ts.VariableDeclaration | ts.ParameterDeclaration, name: string): boolean {
  const type = declaration.type?.getText() ?? "";
  // Whole words only: `window: WindowType` is a DSP window, not the browser's.
  if (/\b(Window|Navigator|typeof globalThis)\b/.test(type)) {
    return false;
  }
  if (name !== "navigator") return true;
  const initializer = declaration.initializer;
  return (
    initializer !== undefined &&
    (ts.isObjectLiteralExpression(initializer) ||
      ts.isArrayLiteralExpression(initializer) ||
      ts.isNumericLiteral(initializer) ||
      isLiteral(initializer))
  );
}

/** The names a scope declares that hide a host global of the same name. */
function declaredIn(scope: ts.Node): ReadonlySet<string> {
  const names = new Set<string>();
  const addVariable = (declaration: ts.VariableDeclaration | ts.ParameterDeclaration): void => {
    const bound = new Set<string>();
    bindingNames(declaration.name, bound);
    for (const name of bound) {
      if (hides(declaration, name)) names.add(name);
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

  constructor(
    private readonly sourceFile: ts.SourceFile,
    private readonly file: string,
  ) {}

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
      evidence: text.length > 120 ? `${text.slice(0, 117)}...` : text,
    });
  }

  private addAll(node: ts.Node, pairs: Pairs): void {
    for (const pair of pairs) this.add(node, pair);
  }

  private shadowed(node: ts.Node, name: string): boolean {
    for (let scope: ts.Node | undefined = node.parent; scope !== undefined; scope = scope.parent) {
      let names = this.scopes.get(scope);
      if (names === undefined) {
        names = declaredIn(scope);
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

  /** Record what `child_process` and media-element names are bound to. */
  private collectBinding(node: ts.Node): void {
    const isProcess = (spec: ts.Node | undefined): boolean =>
      isLiteral(spec) && (spec.text === "child_process" || spec.text === "node:child_process");
    if (ts.isImportDeclaration(node) && isProcess(node.moduleSpecifier) && node.importClause) {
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
    if (ts.isVariableDeclaration(node) && node.initializer !== undefined) {
      let value = unwrap(node.initializer);
      if (ts.isAwaitExpression(value)) value = unwrap(value.expression);
      if (ts.isCallExpression(value) && isProcess(value.arguments[0]) &&
          (value.expression.kind === ts.SyntaxKind.ImportKeyword ||
            value.expression.getText(this.sourceFile) === "require")) {
        if (ts.isIdentifier(node.name)) {
          this.processModules.add(node.name.text);
        } else if (ts.isObjectBindingPattern(node.name)) {
          for (const element of node.name.elements) {
            if (ts.isIdentifier(element.name)) {
              const from = element.propertyName;
              const member = from !== undefined && ts.isIdentifier(from) ? from : element.name;
              this.processFunctions.set(element.name.text, member.text);
            }
          }
        }
      }
    }
    if ((ts.isVariableDeclaration(node) || ts.isParameter(node) || ts.isPropertyDeclaration(node)) &&
        ts.isIdentifier(node.name)) {
      const type = node.type?.getText(this.sourceFile) ?? "";
      const value = node.initializer?.getText(this.sourceFile) ?? "";
      const media = [...MEDIA_TYPES].some((t) => type.includes(t) || value.includes(t)) ||
        value.startsWith("new Audio(") ||
        value.includes("createElement('audio'") || value.includes('createElement("audio"') ||
        value.includes("createElement('video'") || value.includes('createElement("video"');
      if (media) this.mediaNames.add(node.name.text);
    }
  }

  run(): DeviceFinding[] {
    const nodes = this.runtimeNodes();
    for (const node of nodes) this.collectBinding(node);
    for (const node of nodes) {
      if (ts.isIdentifier(node)) this.identifier(node);
      else if (ts.isPropertyAccessExpression(node) || ts.isElementAccessExpression(node)) this.access(node);
      else if (ts.isCallExpression(node)) this.call(node);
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

  /** `deps.navigator` or `win.AudioContext`: a host reached through a holder. */
  private access(node: ts.PropertyAccessExpression | ts.ElementAccessExpression): void {
    const member = memberName(node);
    if (member === "showNotification") this.addAll(node, NOTIFY);
    if (member === "execCommand" || member === "getContext") {
      const parent = node.parent;
      const called = ts.isCallExpression(parent) && parent.expression === node;
      if (!called && !isProbe(node)) this.add(node, null);
    }
    if (member === null || (member !== "navigator" && !ANY_RECEIVER_GLOBALS.has(member))) return;
    const holder = unwrap(node.expression);
    // Chains that start at a global are followed from that identifier.
    if (ts.isIdentifier(holder) && (GLOBAL_NAMES.has(holder.text) || holder.text === "document")) return;
    this.follow(node, member);
  }

  /** One step along a chain; null when the member leads nowhere of interest. */
  private step(state: State, member: string): State | null {
    if (state === "global") {
      if (GLOBAL_NAMES.has(member)) return "global";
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

  // ── Calls ────────────────────────────────────────────────────────────────

  private call(node: ts.CallExpression): void {
    const expression = unwrap(node.expression);
    const name = calleeName(expression);
    const first = node.arguments[0] === undefined ? undefined : unwrap(node.arguments[0]);

    if (node.expression.kind === ts.SyntaxKind.ImportKeyword || name === "require") {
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

  /** `.play()` is a common method name, so the receiver must look like media. */
  private isMedia(receiver: ts.Expression): boolean {
    const text = receiver.getText(this.sourceFile);
    if ([...MEDIA_TYPES].some((t) => text.includes(t))) return true;
    const parts = text.split("?").join("").split(".");
    return parts.some((part) => {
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
    // `regex.exec(..)` is not a process: outside child_process, only the names
    // nothing else uses, and only as a bare or literal-program call.
    if (!SPAWN_NAMES.has(member) || (!known && member === "exec")) return;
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
    const options = node.arguments.map(unwrap).find(ts.isObjectLiteralExpression);
    const shell = options?.properties.some(
      (p) => p.name?.getText(this.sourceFile) === "shell" &&
        !(ts.isPropertyAssignment(p) && p.initializer.kind === ts.SyntaxKind.FalseKeyword),
    );
    if (verdict.opaque || shell === true) this.add(node, null, `${program} runs a script or a shell`);
  }
}

/** Every device finding in one parsed source file. */
export function scanDevices(sourceFile: ts.SourceFile, file: string): DeviceFinding[] {
  return new DeviceScan(sourceFile, file).run();
}
