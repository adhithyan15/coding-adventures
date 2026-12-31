/** Module references from the protected TypeScript parser for VER31f. */

export class NpmModuleAstError extends Error {
  constructor(message) {
    super(message);
    this.name = "NpmModuleAstError";
  }
}

/**
 * Collect the decoded references and their UTF-16 source ranges.
 *
 * The judge supplies its pinned TypeScript parser and the decoded contents
 * of a regular archive member. This function parses the file as data. The
 * inliner can rewrite the AST literal spans, and the judge validates each
 * reference form and its resolution separately.
 */
export function collectNpmModuleReferences(compiler, filename, contents) {
  const runtime = /\.(?:mjs|js)$/.test(filename);
  if (!runtime && !/\.d\.(?:mts|ts)$/.test(filename)) {
    throw new NpmModuleAstError("F8e: unsupported module file type");
  }

  let source;
  try {
    source = compiler.createSourceFile(
      filename,
      contents,
      {
        languageVersion: compiler.ScriptTarget.ESNext,
        jsDocParsingMode: compiler.JSDocParsingMode.ParseAll,
      },
      true,
      runtime ? compiler.ScriptKind.JS : compiler.ScriptKind.TS,
    );
  } catch {
    throw new NpmModuleAstError("F8e: module parser refused the file");
  }
  if (source.parseDiagnostics.length > 0) {
    throw new NpmModuleAstError("F8e: invalid module syntax");
  }
  if (source.amdDependencies.length > 0 || source.moduleName !== undefined) {
    throw new NpmModuleAstError("F8e: AMD module directives are unsupported");
  }

  const references = [];
  const readLiteral = (kind, value) => {
    if (value === undefined || !compiler.isStringLiteral(value)) {
      throw new NpmModuleAstError("F8e: module reference requires one string literal");
    }
    references.push({
      kind,
      value: value.text,
      start: value.getStart(source),
      end: value.end,
    });
  };

  for (const [kind, directives] of [
    ["reference-path", source.referencedFiles],
    ["reference-types", source.typeReferenceDirectives],
    ["reference-lib", source.libReferenceDirectives],
  ]) {
    for (const directive of directives) {
      references.push({
        kind,
        value: directive.fileName,
        start: directive.pos,
        end: directive.end,
      });
    }
  }

  const pending = [source];
  while (pending.length > 0) {
    const node = pending.pop();
    if (compiler.isImportDeclaration(node)) {
      readLiteral("import", node.moduleSpecifier);
    } else if (compiler.isExportDeclaration(node) && node.moduleSpecifier !== undefined) {
      readLiteral("export-from", node.moduleSpecifier);
    } else if (compiler.isJSDocImportTag(node)) {
      readLiteral("jsdoc-import", node.moduleSpecifier);
    } else if (compiler.isImportTypeNode(node)) {
      const literal = compiler.isLiteralTypeNode(node.argument)
        ? node.argument.literal
        : undefined;
      readLiteral("import-type", literal);
    } else if (
      compiler.isImportEqualsDeclaration(node) &&
      compiler.isExternalModuleReference(node.moduleReference)
    ) {
      readLiteral("import-equals", node.moduleReference.expression);
    } else if (compiler.isModuleDeclaration(node) && compiler.isStringLiteral(node.name)) {
      readLiteral("module-declaration", node.name);
    } else if (
      compiler.isCallExpression(node) &&
      node.expression.kind === compiler.SyntaxKind.ImportKeyword
    ) {
      const argument = node.arguments.length === 1 ? node.arguments[0] : undefined;
      readLiteral("dynamic-import", argument);
    }
    // TypeScript's normal child traversal excludes attached JSDoc.
    for (const comment of node.jsDoc ?? []) pending.push(comment);
    compiler.forEachChild(node, (child) => {
      pending.push(child);
    });
  }
  return references.sort((left, right) => left.start - right.start);
}
