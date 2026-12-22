// # The no-ambient-authority checker
//
// A test helper (a test is an application boundary, so it may use the
// compiler and the file system). It reads TypeScript the way the compiler
// does, not with regular expressions, which cannot tell a comment from a
// string and never see `const d = document`.
//
// The rule is an allowlist, not a deny list. Every name used as a *value* must
// either be declared in the file (a variable, a parameter, an import) or be one
// of the pure ECMAScript built-ins below. So a host global nobody thought of
// is refused like the ones everybody knows.
//
// | also refused | why |
// |---|---|
// | `Math` other than `Math.<name>`, and `Math.random` | ambient randomness |
// | import or export from anywhere but inside `src/` | host and third-party modules |
// | `import()`, `import.meta`, `/// <reference>` | the same, by another road |
// | `.constructor`, `.__proto__` | `(() => 0).constructor` is `Function` |
// | a string or template saying `constructor`, `prototype`, … | the same name handed to a lookup |
// | `Object.<other than the few listed>`, `Reflect` | descriptors and definitions reach and rewrite anything |
// | a built-in used as a value (`const o = Object`) | it can then be used under another name |
// | `.prototype`, except compared or `Object.freeze(Own.prototype)` | patching shared behaviour |
// | writing to a built-in; `prepareStackTrace` | the same, and an engine hook |
// | `namespace`, `declare global`, `declare module` | naming a global as if it were local |
// | a value that is only declared (`declare`, `import type`, a bodiless function) | the same |
//
// What it cannot see: a property reached through a computed key
// (`x[key]`, with `key` built at run time). It is a check on our own source,
// not a sandbox.
import ts from "typescript";
import { posix } from "node:path";

const ALLOWED = new Set(
  (
    "Array Boolean Error Infinity JSON Map Math NaN Number Object " +
    "RangeError Set String Symbol TypeError WeakMap WeakSet undefined"
  ).split(" "),
);
const REFLECTIVE = new Set(["constructor", "__proto__"]);
/** Refused as the whole text of a string or template: each can name a way out. */
const REFLECTIVE_TEXT = new Set(
  (
    "constructor __proto__ prototype __defineGetter__ __defineSetter__ " +
    "__lookupGetter__ __lookupSetter__ caller callee prepareStackTrace"
  ).split(" "),
);
/** Engine hooks on `Error`, refused on any object. */
const ENGINE_HOOKS = new Set(["prepareStackTrace", "captureStackTrace", "stackTraceLimit"]);
/** The only members of `Object` the source may use. */
const OBJECT_MEMBERS = new Set(["assign", "create", "freeze", "getPrototypeOf", "hasOwn", "keys"]);
/*
 * The one member of `Reflect` allowed: it calls a function without reading any
 * property of it, which `.bind`, `.call` and `.apply` cannot do. It reaches
 * nothing the caller of it did not already hold.
 */
const REFLECT_MEMBERS = new Set(["apply"]);
/** Built-ins that are plain values; the rest may only be called, built or read from. */
const CONSTANTS = new Set(["undefined", "NaN", "Infinity"]);
const ROOT = "/src";

/** Parse one file on its own: no libraries, so no global has a declaration. */
function compile(path, text) {
  const options = { noLib: true, noResolve: true, target: ts.ScriptTarget.ESNext, module: ts.ModuleKind.ESNext };
  const source = ts.createSourceFile(path, text, ts.ScriptTarget.ESNext, true, ts.ScriptKind.TS);
  const host = {
    getSourceFile: (name) => (name === path ? source : undefined),
    getDefaultLibFileName: () => "lib.d.ts",
    writeFile: () => {},
    getCurrentDirectory: () => ROOT,
    getCanonicalFileName: (name) => name,
    useCaseSensitiveFileNames: () => true,
    getNewLine: () => "\n",
    fileExists: (name) => name === path,
    readFile: (name) => (name === path ? text : undefined),
  };
  const program = ts.createProgram([path], options, host);
  return { program, source, checker: program.getTypeChecker() };
}

/**
 * The ambient-authority violations in `text`, a file at `name` relative to
 * `src/`. An empty array means none found.
 */
export function ambientViolations(text, name = "sample.ts") {
  const path = posix.join(ROOT, name);
  const { program, source, checker } = compile(path, text);
  const found = [];
  const report = (node, what) => {
    const { line } = source.getLineAndCharacterOfPosition(node.getStart(source));
    found.push(`${name}:${line + 1}: ${what}`);
  };

  // A file the parser could not read has not been checked.
  for (const diagnostic of program.getSyntacticDiagnostics(source)) {
    found.push(`${name}: syntax error: ${ts.flattenDiagnosticMessageText(diagnostic.messageText, " ")}`);
  }
  for (const list of [source.referencedFiles, source.typeReferenceDirectives, source.libReferenceDirectives]) {
    for (const directive of list) found.push(`${name}: reference directive ${directive.fileName}`);
  }

  const specifier = (node) => {
    const text = node !== undefined && ts.isStringLiteralLike(node) ? node.text : "";
    const inside = /^\.\.?\//.test(text) && posix.join(posix.dirname(path), text).startsWith(ROOT + "/");
    if (!inside) report(node ?? source, `module specifier ${text}`);
  };

  // A declaration that emits nothing leaves the name meaning the global.
  const ambient = (declaration) => {
    if (ts.isFunctionDeclaration(declaration) && declaration.body === undefined) return true;
    for (let node = declaration; node !== undefined && !ts.isSourceFile(node); node = node.parent) {
      if (node.modifiers?.some((m) => m.kind === ts.SyntaxKind.DeclareKeyword)) return true;
      if ((ts.isImportSpecifier(node) || ts.isImportClause(node)) && node.isTypeOnly) return true;
    }
    return false;
  };
  const local = (symbol) =>
    symbol?.declarations?.some((d) => d.getSourceFile() === source && !ambient(d)) === true;

  const reference = (node, symbol) => {
    const word = node.text;
    if (local(symbol)) return;
    if (word === "Reflect") {
      const use = node.parent;
      const held = ts.isPropertyAccessExpression(use) && use.expression === node && REFLECT_MEMBERS.has(use.name.text);
      return held ? undefined : report(node, "Reflect, other than Reflect.apply");
    }
    if (!ALLOWED.has(word)) return report(node, `ambient name ${word}`);
    if (CONSTANTS.has(word)) return;
    const parent = node.parent;
    const member = ts.isPropertyAccessExpression(parent) && parent.expression === node ? parent.name.text : null;
    const called = (ts.isCallExpression(parent) || ts.isNewExpression(parent)) && parent.expression === node;
    const extended = ts.isExpressionWithTypeArguments(parent) && parent.expression === node;
    const tested =
      ts.isBinaryExpression(parent) &&
      parent.operatorToken.kind === ts.SyntaxKind.InstanceOfKeyword &&
      parent.right === node;
    if (member === null && !called && !extended && !tested) return report(node, `${word} used as a value`);
    // `.prototype` has its own rule, below.
    if (word === "Object" && member !== null && member !== "prototype" && !OBJECT_MEMBERS.has(member)) {
      report(node, `Object.${member}`);
    }
    if (word === "Math" && (member === null || member === "random")) report(node, "Math.random, or Math as a function");
  };

  /** The name a property or element chain starts from: `a` in `(a.b)![c]`. */
  const chainRoot = (node) => {
    while (
      ts.isPropertyAccessExpression(node) ||
      ts.isElementAccessExpression(node) ||
      ts.isParenthesizedExpression(node) ||
      ts.isNonNullExpression(node) ||
      ts.isAsExpression(node)
    ) {
      node = node.expression;
    }
    return node;
  };
  const writesToBuiltin = (target) => {
    const base = chainRoot(target);
    return ts.isIdentifier(base) && !local(checker.getSymbolAtLocation(base));
  };
  const isWrite = (node) => {
    if (ts.isBinaryExpression(node)) {
      const kind = node.operatorToken.kind;
      return kind >= ts.SyntaxKind.FirstAssignment && kind <= ts.SyntaxKind.LastAssignment ? node.left : null;
    }
    if (ts.isDeleteExpression(node)) return node.expression;
    const stepping = [ts.SyntaxKind.PlusPlusToken, ts.SyntaxKind.MinusMinusToken];
    const unary = ts.isPrefixUnaryExpression(node) || ts.isPostfixUnaryExpression(node);
    return unary && stepping.includes(node.operator) ? node.operand : null;
  };

  /** `.prototype` may only be compared, or frozen on a class of our own. */
  const prototypeUse = (node) => {
    const parent = node.parent;
    const equality = [ts.SyntaxKind.EqualsEqualsEqualsToken, ts.SyntaxKind.ExclamationEqualsEqualsToken];
    if (ts.isBinaryExpression(parent) && equality.includes(parent.operatorToken.kind)) return true;
    const base = chainRoot(node);
    return (
      ts.isCallExpression(parent) &&
      parent.expression.getText(source) === "Object.freeze" &&
      ts.isIdentifier(base) &&
      local(checker.getSymbolAtLocation(base))
    );
  };

  const visit = (node) => {
    // Types hold no authority, apart from where they import a module.
    if (ts.isImportTypeNode(node)) return specifier(node.argument.literal);
    if (ts.isInterfaceDeclaration(node) || ts.isTypeAliasDeclaration(node)) return ts.forEachChild(node, visitTypes);
    if (ts.isHeritageClause(node)) {
      // `class A extends B` evaluates B; `implements` does not.
      const evaluated = node.token === ts.SyntaxKind.ExtendsKeyword && ts.isClassLike(node.parent);
      return node.types.forEach((type) => (evaluated ? visit(type.expression) : visitTypes(type)));
    }
    if (ts.isTypeNode(node)) return visitTypes(node);
    if (ts.isModuleDeclaration(node)) return report(node, "namespace, or ambient module or global declaration");

    if (ts.isImportDeclaration(node)) return specifier(node.moduleSpecifier);
    if (ts.isImportEqualsDeclaration(node)) return report(node, "import = declaration");
    if (ts.isExportDeclaration(node)) {
      if (node.moduleSpecifier !== undefined) return specifier(node.moduleSpecifier);
      for (const element of node.exportClause?.elements ?? []) {
        const symbol = checker.getExportSpecifierLocalTargetSymbol(element);
        const word = element.propertyName ?? element.name;
        if (!local(symbol) && !ALLOWED.has(word.text)) report(element, `ambient name ${word.text}`);
      }
      return;
    }
    if (ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword) {
      report(node, "dynamic import()");
    }
    if (ts.isMetaProperty(node) && node.keywordToken === ts.SyntaxKind.ImportKeyword) report(node, "import.meta");

    if (ts.isPropertyAccessExpression(node) && REFLECTIVE.has(node.name.text)) report(node, `.${node.name.text}`);
    if (ts.isPropertyAccessExpression(node) && ENGINE_HOOKS.has(node.name.text)) report(node, `.${node.name.text}`);
    if (ts.isPropertyAccessExpression(node) && node.name.text === "prototype" && !prototypeUse(node)) {
      report(node, ".prototype, other than compared or frozen");
    }
    if ((ts.isStringLiteralLike(node) || ts.isTemplateLiteralToken(node)) && REFLECTIVE_TEXT.has(node.text)) {
      report(node, `the text "${node.text}"`);
    }
    const written = isWrite(node);
    if (written !== null && writesToBuiltin(written)) report(node, "writes to a built-in");
    if (ts.isElementAccessExpression(node)) {
      const key = node.argumentExpression;
      if (ts.isStringLiteralLike(key) && REFLECTIVE.has(key.text)) report(node, `["${key.text}"]`);
    }
    if (ts.isBindingElement(node)) {
      const key = node.propertyName ?? node.name;
      if ((ts.isIdentifier(key) || ts.isStringLiteral(key)) && REFLECTIVE.has(key.text)) report(node, `{ ${key.text} }`);
    }

    if (ts.isIdentifier(node)) {
      const parent = node.parent;
      if (ts.isShorthandPropertyAssignment(parent) && parent.name === node) {
        return reference(node, checker.getShorthandAssignmentValueSymbol(parent));
      }
      // Declaration names, property names and labels refer to nothing.
      const named = parent.name === node || parent.propertyName === node || parent.label === node;
      if (!named) reference(node, checker.getSymbolAtLocation(node));
      return;
    }
    ts.forEachChild(node, visit);
  };
  const visitTypes = (node) => {
    if (ts.isImportTypeNode(node)) return specifier(node.argument.literal);
    ts.forEachChild(node, visitTypes);
  };

  visit(source);
  return found;
}
