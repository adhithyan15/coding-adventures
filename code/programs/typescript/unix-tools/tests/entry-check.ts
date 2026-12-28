/**
 * entry-check -- reads a tool's source as a syntax tree and lists everything
 * that could make it act, or decide not to, other than through the one guard.
 *
 * A line-by-line pattern sees only the spelling it was written for. These
 * rules are about shape, so layout and renaming do not get past them:
 *
 *   1. The only statement that does anything on load is the last one, and it
 *      is exactly `runAsTool(import.meta.url, run);` (or `runAsProgram`),
 *      with that function imported from `./node-io.js`.
 *   2. Everything else at the top is a declaration, whose initialiser calls
 *      nothing but the few path helpers below.
 *   3. The file never names `process` or `globalThis`, so it has no
 *      environment to consult.
 *
 * It proves nothing about `node-io.ts`, where the decision is made; that is
 * what the subprocess tests are for.
 */

import ts from "typescript";

/** What a top-level initialiser may call. Each only computes a value. */
const PURE = new Set([
  "fileURLToPath",
  "path.dirname",
  "path.resolve",
  "path.join",
  "Object.freeze",
  "new Set",
  "new Map",
]);

const GUARDS = ["runAsTool", "runAsProgram"];

/** Modules that hand out the process under another name. */
const BANNED_MODULES = ["process", "node:process"];

export function entryProblems(text: string): string[] {
  const source = ts.createSourceFile("tool.ts", text, ts.ScriptTarget.Latest, true);
  const problems: string[] = [];
  const report = (node: ts.Node, why: string) => {
    const { line } = source.getLineAndCharacterOfPosition(node.getStart(source));
    problems.push(`${line + 1}: ${why}`);
  };

  /** Calls made while `node` is evaluated; function bodies wait to be called. */
  const onLoad = (node: ts.Node): void => {
    if (ts.isFunctionLike(node)) return;
    if (ts.isCallExpression(node) || ts.isNewExpression(node)) {
      const name = (ts.isNewExpression(node) ? "new " : "") + node.expression.getText(source);
      if (!PURE.has(name)) report(node, `calls ${name} on load`);
    }
    if (ts.isTaggedTemplateExpression(node) || ts.isAwaitExpression(node)) {
      report(node, "runs code on load");
    }
    if (ts.isClassStaticBlockDeclaration(node)) report(node, "static block runs on load");
    ts.forEachChild(node, onLoad);
  };

  const imported = new Set<string>();
  let guards = 0;

  source.statements.forEach((statement, index) => {
    if (ts.isImportDeclaration(statement)) {
      const from = (statement.moduleSpecifier as ts.StringLiteral).text;
      if (!statement.importClause) report(statement, "imports a module for its effects");
      if (BANNED_MODULES.includes(from)) report(statement, `imports ${from}`);
      const bindings = statement.importClause?.namedBindings;
      if (from === "./node-io.js" && bindings && ts.isNamedImports(bindings)) {
        for (const element of bindings.elements) {
          if (!element.propertyName) imported.add(element.name.text);
        }
      }
    } else if (ts.isExpressionStatement(statement)) {
      const call = statement.expression;
      const exact =
        ts.isCallExpression(call) &&
        ts.isIdentifier(call.expression) &&
        GUARDS.includes(call.expression.text) &&
        imported.has(call.expression.text) &&
        call.arguments.map((a) => a.getText(source)).join(",") === "import.meta.url,run";
      if (!exact) report(statement, "a top-level statement other than the guard");
      else if (index !== source.statements.length - 1) report(statement, "the guard is not last");
      else guards++;
    } else if (
      ts.isVariableStatement(statement) ||
      ts.isClassDeclaration(statement) ||
      ts.isEnumDeclaration(statement) ||
      ts.isExportAssignment(statement)
    ) {
      onLoad(statement);
    } else if (
      !ts.isFunctionDeclaration(statement) &&
      !ts.isInterfaceDeclaration(statement) &&
      !ts.isTypeAliasDeclaration(statement) &&
      !ts.isExportDeclaration(statement)
    ) {
      // `if`, `for`, `try`, a block, a namespace: all of them act on load.
      report(statement, "a top-level statement other than the guard");
    }
  });

  const names = (node: ts.Node): void => {
    // Type positions name nothing at run time.
    if (ts.isTypeNode(node)) return;
    if (ts.isIdentifier(node) && (node.text === "process" || node.text === "globalThis")) {
      report(node, `names ${node.text}`);
    }
    ts.forEachChild(node, names);
  };
  names(source);

  if (guards !== 1) problems.push(`found ${guards} guards, wanted 1`);
  return problems;
}
