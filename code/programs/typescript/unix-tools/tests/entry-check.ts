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
 *      nothing but the few path helpers below. It reads no member (a getter is
 *      a call), destructures and spreads nothing, assigns nothing, and has no
 *      computed name or decorator. `import.meta.url` is the one exception.
 *      Nor is anything built that an allowed helper could call back into: no
 *      getter or setter, no object or static member named `toString` or
 *      `valueOf`, no method written inside a helper's arguments, and no
 *      `using`, whose disposer runs when the module finishes loading.
 *   3. No top-level name stands in for one of those helpers or guards, and no
 *      re-export loads a further module.
 *   4. The file never names `process` or `globalThis`, so it has no
 *      environment to consult.
 *   5. A file that does not parse is a problem in itself: the parser recovers
 *      quietly, and the tree it guesses at proves nothing.
 *
 * Names are compared as the language reads them, not as they are typed:
 * `p\u0061th` is `path`.
 *
 * Not covered: an object with methods may be declared and then handed to a
 * helper by name (`const o = { codePointAt() {} }`), since tools do hold such
 * objects; and a function lent by name (`{ next: run }`) is not recognised as
 * a method. Only `toString` and `valueOf` are caught in both. Operators that
 * convert an object to a primitive (`${o}`, `o + 1`, `instanceof`) can run
 * what it inherits or imports, iterating an imported value runs its iterator,
 * and an imported module's own load is that module's business.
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

/** What the language calls, unasked, to turn an object into a primitive. */
const CONVERSIONS = ["toString", "valueOf"];

/**
 * The names those rest on, and where each may come from. `null` is a global,
 * which nothing may redeclare.
 */
const RESERVED = new Map<string, string | null>([
  ["fileURLToPath", "node:url"],
  ["path", "node:path"],
  ["runAsTool", "./node-io.js"],
  ["runAsProgram", "./node-io.js"],
  ["Object", null],
  ["Set", null],
  ["Map", null],
]);

/** Modules that hand out the process under another name. */
const BANNED_MODULES = ["process", "node:process"];

export function entryProblems(text: string): string[] {
  const source = ts.createSourceFile("tool.ts", text, ts.ScriptTarget.Latest, true);
  const { diagnostics = [] } = ts.transpileModule(text, {
    reportDiagnostics: true,
    compilerOptions: { target: ts.ScriptTarget.Latest, module: ts.ModuleKind.ESNext },
  });
  const problems: string[] = diagnostics.map(
    (d) => `does not parse: ${ts.flattenDiagnosticMessageText(d.messageText, " ")}`,
  );
  const report = (node: ts.Node, why: string) => {
    const { line } = source.getLineAndCharacterOfPosition(node.getStart(source));
    problems.push(`${line + 1}: ${why}`);
  };

  /**
   * The name a node stands for. Source text is only a spelling of it: the
   * parser has already turned `p\u0061th` into `path` in an identifier's
   * `text`, and in a quoted member name's. A dotted chain is read the same
   * way, link by link; anything else is left as written, and matches nothing.
   * A string is unquoted only where it names a member or a declaration:
   * elsewhere `"run"` is a value, not the function `run`.
   */
  const spelled = (node: ts.Node): string => {
    if (ts.isIdentifier(node)) return node.text;
    if (ts.isStringLiteral(node) && (node.parent as { name?: ts.Node }).name === node) {
      return node.text;
    }
    if (ts.isPropertyAccessExpression(node) && !node.questionDotToken) {
      return `${spelled(node.expression)}.${node.name.text}`;
    }
    return node.getText(source);
  };

  /**
   * Whether a function is written anywhere in an expression. Parentheses, a
   * cast, `satisfies` or a conditional hand on the function they wrap, so
   * looking only at the outermost node would miss it.
   */
  const holdsFunction = (node: ts.Node): boolean =>
    ts.isArrowFunction(node) ||
    ts.isFunctionExpression(node) ||
    (ts.forEachChild(node, (child) => holdsFunction(child) || undefined) ?? false);

  /**
   * Whether a member is one an allowed helper may run. A helper only computes
   * a value, but computing it can call back into its argument:
   * `fileURLToPath` converts `pathname` to a string, so a `toString` there
   * runs. A conversion is refused on anything that exists on load. Another
   * method is refused only where it is written inside a call's arguments (the
   * call being an allowed one, or already reported). An instance method is
   * harmless, since nothing on load makes an instance.
   */
  const callable = (node: ts.Node): boolean => {
    const inObject = ts.isObjectLiteralExpression(node.parent);
    const isStatic =
      ts.isClassElement(node) &&
      (ts.getCombinedModifierFlags(node) & ts.ModifierFlags.Static) !== 0;
    if (!inObject && !isStatic) return false;
    if (
      !ts.isMethodDeclaration(node) &&
      !ts.isPropertyAssignment(node) &&
      !ts.isShorthandPropertyAssignment(node) &&
      !ts.isPropertyDeclaration(node)
    ) {
      return false;
    }
    if (CONVERSIONS.includes(spelled(node.name))) return true;
    if (!ts.findAncestor(node, (a) => ts.isCallExpression(a) || ts.isNewExpression(a))) {
      return false;
    }
    if (ts.isMethodDeclaration(node)) return true;
    const value = ts.isShorthandPropertyAssignment(node) ? undefined : node.initializer;
    return !!value && holdsFunction(value);
  };

  /** What runs while `node` is evaluated; function bodies wait to be called. */
  const onLoad = (node: ts.Node): void => {
    // Types are erased. A class's `extends` clause looks like one but is not.
    if (ts.isHeritageClause(node) && node.token === ts.SyntaxKind.ImplementsKeyword) return;
    if (ts.isTypeNode(node) && !ts.isExpressionWithTypeArguments(node)) return;
    // Both run when a class or object is built, even on a method.
    if (ts.isComputedPropertyName(node)) return report(node, "computed name runs on load");
    if (ts.isDecorator(node)) return report(node, "decorator runs on load");
    // An accessor is a call spelled as a read, and a helper reads its argument.
    // So these come before the rule that lets a function's body wait.
    if (ts.isGetAccessorDeclaration(node) || ts.isSetAccessorDeclaration(node)) {
      return report(node, "accessor may run on load");
    }
    if (callable(node)) return report(node, "method may run on load");
    if (ts.isFunctionLike(node)) {
      // The body waits; the name and the decorators do not.
      if (node.name) onLoad(node.name);
      if (ts.canHaveDecorators(node)) ts.getDecorators(node)?.forEach(onLoad);
      node.parameters.forEach((p) => ts.getDecorators(p)?.forEach(onLoad));
      return;
    }
    if (ts.isCallExpression(node) || ts.isNewExpression(node)) {
      const name = (ts.isNewExpression(node) ? "new " : "") + spelled(node.expression);
      if (!PURE.has(name)) report(node, `calls ${name} on load`);
      // An allowed callee has been judged; only its arguments are left.
      else return node.arguments?.forEach(onLoad);
    }
    if (ts.isPropertyAccessExpression(node) || ts.isElementAccessExpression(node)) {
      if (node.getText(source) !== "import.meta.url") report(node, "reads a member on load");
      return;
    }
    if (ts.isObjectBindingPattern(node) || ts.isArrayBindingPattern(node)) {
      report(node, "destructures on load");
    }
    if (ts.isSpreadElement(node) || ts.isSpreadAssignment(node)) report(node, "spreads on load");
    if (
      (ts.isBinaryExpression(node) &&
        node.operatorToken.kind >= ts.SyntaxKind.FirstAssignment &&
        node.operatorToken.kind <= ts.SyntaxKind.LastAssignment) ||
      ts.isDeleteExpression(node) ||
      ts.isPostfixUnaryExpression(node) ||
      (ts.isPrefixUnaryExpression(node) &&
        (node.operator === ts.SyntaxKind.PlusPlusToken ||
          node.operator === ts.SyntaxKind.MinusMinusToken))
    ) {
      report(node, "assigns on load");
    }
    if (ts.isTaggedTemplateExpression(node) || ts.isAwaitExpression(node)) {
      report(node, "runs code on load");
    }
    if (ts.isClassStaticBlockDeclaration(node)) report(node, "static block runs on load");
    ts.forEachChild(node, onLoad);
  };

  /** A top-level name, which must not take the place of a trusted one. */
  const declares = (name: ts.Node | undefined, from: string | null = null): void => {
    if (!name) return;
    if (ts.isObjectBindingPattern(name) || ts.isArrayBindingPattern(name)) {
      for (const element of name.elements) {
        if (ts.isBindingElement(element)) declares(element.name, from);
      }
      return;
    }
    const text = spelled(name);
    if (RESERVED.has(text) && (from === null || RESERVED.get(text) !== from)) {
      report(name, `redeclares ${text}`);
    }
  };

  const imported = new Set<string>();
  let guards = 0;

  source.statements.forEach((statement, index) => {
    if (ts.isImportDeclaration(statement)) {
      const from = (statement.moduleSpecifier as ts.StringLiteral).text;
      if (!statement.importClause) report(statement, "imports a module for its effects");
      if (BANNED_MODULES.includes(from)) report(statement, `imports ${from}`);
      const bindings = statement.importClause?.namedBindings;
      declares(statement.importClause?.name);
      if (bindings && ts.isNamespaceImport(bindings)) declares(bindings.name, from);
      else if (bindings) {
        // An alias would bring some other export in under a trusted name.
        for (const e of bindings.elements) declares(e.name, e.propertyName ? null : from);
      }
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
      if (ts.isVariableStatement(statement)) {
        // `using` and `await using` call the value's disposer on the way out.
        if (statement.declarationList.flags & ts.NodeFlags.Using) {
          report(statement, "disposes of a value on load");
        }
        for (const d of statement.declarationList.declarations) declares(d.name);
      } else if (!ts.isExportAssignment(statement)) {
        declares(statement.name);
      }
      onLoad(statement);
    } else if (ts.isFunctionDeclaration(statement)) {
      declares(statement.name);
    } else if (ts.isExportDeclaration(statement)) {
      // `export ... from` loads a module just as a bare `import` does.
      if (statement.moduleSpecifier && !statement.isTypeOnly) {
        report(statement, "re-exports from a module");
      }
    } else if (
      !ts.isInterfaceDeclaration(statement) &&
      !ts.isTypeAliasDeclaration(statement)
    ) {
      // `if`, `for`, `try`, a block, a namespace: all of them act on load.
      report(statement, "a top-level statement other than the guard");
    }
  });

  const names = (node: ts.Node): void => {
    // Type positions name nothing at run time.
    if (ts.isTypeNode(node) && !ts.isExpressionWithTypeArguments(node)) return;
    if (ts.isIdentifier(node) && (node.text === "process" || node.text === "globalThis")) {
      report(node, `names ${node.text}`);
    }
    ts.forEachChild(node, names);
  };
  names(source);

  if (guards !== 1) problems.push(`found ${guards} guards, wanted 1`);
  return problems;
}
