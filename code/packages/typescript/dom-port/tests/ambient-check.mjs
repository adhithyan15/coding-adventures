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
// | `declare global`, `declare module`, a used `declare` value | naming a global as if it were local |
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

  const ambient = (declaration) => {
    for (let node = declaration; node !== undefined && !ts.isSourceFile(node); node = node.parent) {
      if (node.modifiers?.some((m) => m.kind === ts.SyntaxKind.DeclareKeyword)) return true;
    }
    return false;
  };
  const local = (symbol) =>
    symbol?.declarations?.some((d) => d.getSourceFile() === source && !ambient(d)) === true;

  const reference = (node, symbol) => {
    const word = node.text;
    if (local(symbol)) return;
    if (!ALLOWED.has(word)) return report(node, `ambient name ${word}`);
    if (word === "Math") {
      const use = node.parent;
      const member = ts.isPropertyAccessExpression(use) && use.expression === node ? use.name.text : null;
      if (member === null || member === "random") report(node, "Math.random, or Math used as a value");
    }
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
    if (ts.isModuleDeclaration(node) && (ambient(node) || ts.isStringLiteral(node.name))) {
      return report(node, "ambient module or global declaration");
    }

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
