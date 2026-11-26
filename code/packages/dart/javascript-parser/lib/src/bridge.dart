/// `ASTNode` → `javascript_ast` [Program] bridge (CLOC12.136).
///
/// The generic [GrammarParser] produces an [ASTNode] tree whose nodes
/// are labelled by *grammar rule name* (e.g. `"if_statement"`,
/// `"additive_expression"`) and whose children are a flat list of
/// either nested [ASTNode]s or raw [Token]s — reflecting the exact
/// EBNF structure of the grammar rule that matched.
///
/// This module converts that generic tree into the typed [Program]
/// that every downstream consumer (typechecker, optimization passes,
/// emitter) expects. Any grammar rule outside the typed slice
/// returns a [BridgeError] with [BridgeError.isUnsupportedSyntax] so
/// callers can degrade gracefully (fall back to WHITESPACE_ONLY
/// output for SIMPLE/ADVANCED levels).
///
/// Children layout: the grammar parser *flattens* every matched EBNF
/// element into the parent node's `children` list. Repetition
/// `{ x }` appends each iteration's children in-place (no wrapper
/// node), so binary expression rules produce
/// `[Node, Token(op), Node, Token(op), Node, ...]`.
///
/// Token model: Dart [Token]s carry `type` as the grammar token name
/// verbatim (`NAME`, `NUMBER`, `STRING`, `KEYWORD`, `BIGINT`,
/// `REGEX`, `TEMPLATE_NO_SUB`, …) — the alias-resolved
/// `alias ?? name` form — rather than the reference's
/// `TokenType`/`type_name` pair. The bridge switches on that string.
library;

import 'package:coding_adventures_javascript_ast/javascript_ast.dart' as jsast;
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;

/// Error thrown when the bridge cannot convert an [ASTNode] subtree
/// to a typed `javascript_ast` node.
class BridgeError implements Exception {
  const BridgeError._(this.message, this.isUnsupportedSyntax);

  /// The grammar rule is valid JavaScript but is not yet covered by
  /// the typed AST slice. Callers should degrade gracefully (e.g.
  /// fall back to identity / WHITESPACE_ONLY output).
  factory BridgeError.unsupportedSyntax(String rule, String location) =>
      BridgeError._(
        "UnsupportedSyntax: grammar rule '$rule' at $location is not yet covered by Phase 1 of the typed AST",
        true,
      );

  /// The node structure does not match the expected shape. This
  /// indicates a mismatch between the grammar and the bridge — a bug.
  factory BridgeError.internalError(String rule, String message) =>
      BridgeError._(
        "InternalError in bridge for rule '$rule': $message",
        false,
      );

  final String message;

  /// True for valid-but-uncovered syntax (graceful fallback);
  /// false for bridge/grammar mismatches (bugs).
  final bool isUnsupportedSyntax;

  @override
  String toString() => message;
}

/// Convert an [ASTNode] (root rule: `"program"`) produced by the
/// grammar-driven JavaScript parser into a typed [jsast.Program].
///
/// Throws [BridgeError] for any grammar rule not yet covered.
jsast.Program grammarToProgram(ASTNode node, EsVersion version) {
  if (node.ruleName != 'program') {
    throw BridgeError.internalError(
      node.ruleName,
      "expected root rule 'program', got '${node.ruleName}'",
    );
  }
  return _convertProgram(node, version);
}

// =========================================================================
// Children helpers
// =========================================================================

/// All [ASTNode] children, in order.
List<ASTNode> _nodeChildren(ASTNode node) => [
      for (final c in node.children)
        if (c is ASTNode) c
    ];

/// All Token values from the children (skips Node children).
List<String> _tokenVals(ASTNode node) => [
      for (final c in node.children)
        if (c is Token) c.value
    ];

/// True if the children list contains a Token with this exact value.
bool _hasToken(ASTNode node, String val) =>
    node.children.any((c) => c is Token && c.value == val);

/// The leftmost terminal token value in a subtree, descending through
/// Node children to the first [Token] leaf (depth-first, left to
/// right). Returns null for a subtree with no tokens at all. Used to
/// tell a bare block body `=> {…}` (leftmost `{`) from a
/// parenthesised object body `=> ({…})` (leftmost `(`).
String? _leftmostToken(ASTNode node) {
  for (final c in node.children) {
    if (c is Token) return c.value;
    if (c is ASTNode) {
      final v = _leftmostToken(c);
      if (v != null) return v;
    }
  }
  return null;
}

/// Extract an identifier or property name from either a direct Token
/// or an `identifier_name` grammar Node.
String? _extractIdentName(Object? item) {
  if (item is Token) return item.value;
  if (item is ASTNode &&
      (item.ruleName == 'reserved_word' ||
          item.ruleName == 'identifier_name')) {
    return _leftmostToken(item);
  }
  return null;
}

/// If there is exactly one Node child, return it; else null.
ASTNode? _soleNode(ASTNode node) {
  final nodes = _nodeChildren(node);
  return nodes.length == 1 ? nodes[0] : null;
}

/// The first element satisfying [test], or null if none does.
T? _firstWhereOrNull<T>(Iterable<T> items, bool Function(T) test) {
  for (final item in items) {
    if (test(item)) return item;
  }
  return null;
}

/// Location string for error messages.
String _loc(ASTNode node) {
  final l = node.startLine;
  final c = node.startColumn;
  if (l != null && c != null) return '$l:$c';
  if (l != null) return '$l:?';
  return '?:?';
}

Never _unsupported(ASTNode node) =>
    throw BridgeError.unsupportedSyntax(node.ruleName, _loc(node));

Never _internal(ASTNode node, String msg) =>
    throw BridgeError.internalError(node.ruleName, msg);

// =========================================================================
// Program
// =========================================================================

jsast.Program _convertProgram(ASTNode node, EsVersion version) {
  // program = [ HASHBANG ] { source_element }
  // Children: optional Token(#!) plus Node("source_element") per statement/decl.
  final body = <jsast.ProgramItem>[];
  for (final child in _nodeChildren(node)) {
    body.add(_convertSourceElement(child));
  }
  return jsast.Program(
    version: version,
    sourceType: jsast.SourceType.script,
    body: body,
  );
}

jsast.ProgramItem _convertSourceElement(ASTNode node) {
  // source_element = import_declaration | export_declaration
  //                | function_declaration | generator_declaration
  //                | async_function_declaration | async_generator_declaration
  //                | decorated_class_declaration | class_declaration
  //                | statement ;
  // Alternation → exactly one child Node.
  final child = _soleNode(node);
  if (child == null) _internal(node, 'expected 1 child');
  return _convertSourceElementChild(child);
}

/// Convert the one alternative a `source_element` matched. Blocks and
/// switch clauses reuse it through [_convertStatementListItem],
/// because their items are the same alternatives inlined into the
/// parent rule.
jsast.ProgramItem _convertSourceElementChild(ASTNode child) {
  switch (child.ruleName) {
    // `function_declaration` and `generator_declaration` share the same
    // converter — the `*` distinguishes them and sets the `generator` flag.
    case 'function_declaration':
    case 'generator_declaration':
      return jsast.DeclarationItem(_convertFunctionDeclaration(child));
    // A class *declaration* (`class C { … }`). The grammar wraps it in
    // `decorated_class_declaration` (the outer rule that would also carry
    // `@decorator`s); the bare `class_declaration` alternative is handled
    // too for robustness. A decorated form with actual decorators carries
    // extra child nodes this slice does not model, so it DECLINES (safe
    // WHITESPACE_ONLY fallback).
    case 'decorated_class_declaration':
      final kids = _nodeChildren(child);
      if (kids.length == 1 && kids[0].ruleName == 'class_declaration') {
        return jsast.DeclarationItem(_convertClassDeclaration(kids[0]));
      }
      _unsupported(child);
    case 'class_declaration':
      return jsast.DeclarationItem(_convertClassDeclaration(child));
    // An ES-module `import` declaration. Recognised shapes: side-effect
    // (`import "y"`), default (`import x from "y"`), namespace
    // (`import * as ns from "y"`), and named
    // (`import {a, b as c} from "y"`), plus default-plus-named
    // (`import x, {a} from "y"`). Anything the converter does not
    // recognise DECLINES to WHITESPACE_ONLY.
    case 'import_declaration':
      return jsast.DeclarationItem(_convertImportDeclaration(child));
    // An ES-module `export` declaration. Recognised shapes: named
    // (`export {a, b as c}`), re-export (`export {a} from "y"`),
    // export-all (`export * from "y"`), default (`export default …`),
    // and declaration exports (`export const/var/function/class …`).
    // Anything unrecognised DECLINES.
    case 'export_declaration':
      return jsast.DeclarationItem(_convertExportDeclaration(child));
    case 'statement':
      return jsast.StatementItem(_convertStatement(child));
    // ES2015 lists `lexical_declaration` beside `statement` here; later
    // editions reach it through `statement`. Either way it is the same node.
    case 'lexical_declaration':
      return jsast.StatementItem(
        jsast.DeclarationStatement(_convertLexicalDeclaration(child)),
      );
    // variable_statement lands inside statement
    default:
      _unsupported(child);
  }
}

/// One item of a block, `case` clause or `default` clause: ECMA-262's
/// StatementListItem, a statement *or* a declaration.
///
/// ```text
///   block       = LBRACE { ( function_declaration | … | class_declaration | statement ) } RBRACE ;
///   case_clause = "case" expression COLON { ( … | statement ) } ;
/// ```
///
/// The group is inlined, so each child is the matched alternative
/// itself: a `statement` node or a declaration node. A function or
/// class declaration becomes [jsast.DeclarationStatement], the same
/// node a function body holds. Import and export are
/// module-top-level only and are not in the group, so the last arm is
/// unreachable from the grammar; it declines rather than mis-bridges.
jsast.Statement _convertStatementListItem(ASTNode node) {
  final item = _convertSourceElementChild(node);
  if (item is jsast.StatementItem) return item.statement;
  final decl = (item as jsast.DeclarationItem).declaration;
  if (decl is jsast.FunctionDeclaration || decl is jsast.ClassDeclaration) {
    return jsast.DeclarationStatement(decl);
  }
  _unsupported(node);
}

/// Convert an `import_declaration` grammar node into an
/// [jsast.ImportDeclaration]. Grammar shape (verified by a parse-tree
/// probe):
///
/// ```text
///   import_declaration = Token("import"),
///                        ( module_specifier                    // side-effect
///                        | import_clause , from_clause ),      // with bindings
///                        Token(";") ;
///   import_clause  = [ default_import ] , [ Token(",") ] ,
///                    [ namespace_import | named_imports ] ;
///   default_import   = Token(name) ;                            // `x`
///   namespace_import = Token("*"), Token("as"), Token(name) ;   // `* as ns`
///   named_imports    = Token("{"),
///                      { import_specifier , [ Token(",") ] },
///                      Token("}") ;
///   import_specifier = Token(name) , [ Token("as"), Token(name) ] ; // `a`/`a as c`
/// ```
///
/// The source string rides a `String` token inside `module_specifier`
/// (the side-effect form) or `from_clause` (the with-bindings form);
/// the lexer stores it *unquoted*, so we rebuild the raw `"…"` form
/// for the [jsast.StringLiteral]. Any shape the arms below do not
/// recognise DECLINES via [_unsupported] (a safe WHITESPACE_ONLY
/// fallback), never a mis-bridge.
jsast.ImportDeclaration _convertImportDeclaration(ASTNode node) {
  final kids = _nodeChildren(node);
  final specifiers = <jsast.ImportSpecifier>[];
  final ASTNode sourceNode;
  if (kids.length == 1 && kids[0].ruleName == 'module_specifier') {
    // Side-effect import `import "y";` — no clause; the source is the
    // direct `module_specifier` child.
    sourceNode = kids[0];
  } else if (kids.length == 2 &&
      kids[0].ruleName == 'import_clause' &&
      kids[1].ruleName == 'from_clause') {
    // Import with bindings `import <clause> from "y";`.
    final clause = kids[0];
    final from = kids[1];
    for (final part in _nodeChildren(clause)) {
      switch (part.ruleName) {
        // `x` — default binding.
        case 'default_import':
          final vals = _tokenVals(part);
          if (vals.length != 1) _unsupported(part);
          specifiers.add(jsast.DefaultImport(
            jsast.Identifier(name: vals[0]),
          ));
        // `* as ns` — namespace binding; the local name is the last token.
        case 'namespace_import':
          final vals = _tokenVals(part);
          if (vals.length != 3 || vals[0] != '*' || vals[1] != 'as') {
            _unsupported(part);
          }
          specifiers.add(jsast.NamespaceImport(
            jsast.Identifier(name: vals[2]),
          ));
        // `{a, b as c}` — zero or more named specifiers.
        case 'named_imports':
          for (final spec in _nodeChildren(part)) {
            if (spec.ruleName != 'import_specifier') _unsupported(spec);
            // `a` → imported == local == a ;
            // `a as c` → imported = a, local = c.
            final vals = _tokenVals(spec);
            final String imported;
            final String local;
            if (vals.length == 1) {
              imported = vals[0];
              local = vals[0];
            } else if (vals.length == 3 && vals[1] == 'as') {
              imported = vals[0];
              local = vals[2];
            } else {
              _unsupported(spec);
            }
            specifiers.add(jsast.NamedImport(
              imported: jsast.Identifier(name: imported),
              local: jsast.Identifier(name: local),
            ));
          }
        default:
          _unsupported(part);
      }
    }
    sourceNode = from;
  } else {
    _unsupported(node);
  }
  final source = _importSource(sourceNode);
  if (source == null) _unsupported(sourceNode);
  return jsast.ImportDeclaration(specifiers: specifiers, source: source);
}

/// Pull the module-specifier string out of a `module_specifier` or
/// `from_clause` node: the first `String`-typed token among the
/// node's direct children. The lexer stores the value unquoted (`y`,
/// not `"y"`), so we rebuild a double-quoted `raw` for the
/// [jsast.StringLiteral]. The escapes are decoded into `value` via
/// [_decodeStringEscapes], matching expression string literals and
/// object property keys.
jsast.StringLiteral? _importSource(ASTNode node) {
  for (final c in node.children) {
    if (c is Token && c.type == 'STRING') {
      return jsast.StringLiteral(
        cv: c.cv,
        value: _decodeStringEscapes(c.value),
        raw: '"${c.value}"',
      );
    }
  }
  return null;
}

/// Convert an `export_declaration` grammar node into a [jsast.Declaration]
/// (one of the three `Export*` variants). Grammar shape (verified by a
/// parse-tree probe):
///
/// ```text
///   export_declaration =
///       Token("export"),
///       ( named_exports [ , from_clause ]                    // export {a}[from"y"]
///       | Token("*"), from_clause                            // export * from "y"
///       | Token("default"), ( assignment_expression          // export default 1
///                           | function_declaration            // export default fn
///                           | decorated_class_declaration )   // export default class
///       | lexical_declaration | variable_statement            // export const/var …
///       | function_declaration                                // export function …
///       | decorated_class_declaration ),                      // export class …
///       Token(";") ? ;
///   named_exports    = Token("{"), { export_specifier, [Token(",")] }, Token("}");
///   export_specifier = Token(name) , [ Token("as"), Token(name) ]; // `a`/`a as c`
/// ```
///
/// The inner declaration/expression is bridged by reusing the existing
/// `_convert*` helpers, so every construct those already model works
/// inside an `export`. Any unrecognised shape DECLINES via
/// [_unsupported] (safe WHITESPACE_ONLY fallback), never a mis-bridge.
jsast.Declaration _convertExportDeclaration(ASTNode node) {
  final kids = _nodeChildren(node);

  // `export default <expr | function | class>`.
  if (_hasToken(node, 'default')) {
    if (kids.isEmpty) _internal(node, 'export default: missing operand');
    final child = kids.first;
    final jsast.ExportDefaultKind kind;
    switch (child.ruleName) {
      case 'function_declaration':
      case 'generator_declaration':
        kind = jsast.DefaultFunction(_convertFunctionDeclaration(child));
      case 'decorated_class_declaration':
        final inner = _nodeChildren(child);
        if (inner.length == 1 && inner[0].ruleName == 'class_declaration') {
          kind = jsast.DefaultClass(_convertClassDeclaration(inner[0]));
        } else {
          _unsupported(child);
        }
      case 'class_declaration':
        kind = jsast.DefaultClass(_convertClassDeclaration(child));
      // Anything else is an expression operand (`export default 1`,
      // `export default foo()`); `_convertExpression` dispatches on the
      // expression rule (`assignment_expression`, …).
      default:
        kind = jsast.DefaultExpression(_convertExpression(child));
    }
    return jsast.ExportDefaultDeclaration(declaration: kind);
  }

  // `export * from "y"` — the `*` is a token; the sole node child is the
  // `from_clause`. (`export * as ns from "y"` fails at parse, so a namespace
  // binding never reaches here → `exported` is always null.)
  if (_hasToken(node, '*')) {
    final from = _firstWhereOrNull(kids, (n) => n.ruleName == 'from_clause');
    if (from == null) _unsupported(node);
    final source = _importSource(from);
    if (source == null) _unsupported(from);
    return jsast.ExportAllDeclaration(source: source);
  }

  // `export { a, b as c }` / `export { a } from "y"` — a named-specifier
  // export, optionally re-exporting from another module.
  final named = _firstWhereOrNull(kids, (n) => n.ruleName == 'named_exports');
  if (named != null) {
    final specifiers = <jsast.ExportSpecifier>[];
    for (final spec in _nodeChildren(named)) {
      if (spec.ruleName != 'export_specifier') _unsupported(spec);
      // `a` → local == exported == a ; `a as c` → local = a, exported = c.
      final vals = _tokenVals(spec);
      final String local;
      final String exported;
      if (vals.length == 1) {
        local = vals[0];
        exported = vals[0];
      } else if (vals.length == 3 && vals[1] == 'as') {
        local = vals[0];
        exported = vals[2];
      } else {
        _unsupported(spec);
      }
      specifiers.add(jsast.ExportSpecifier(
        local: jsast.Identifier(name: local),
        exported: jsast.Identifier(name: exported),
      ));
    }
    final fromClause =
        _firstWhereOrNull(kids, (n) => n.ruleName == 'from_clause');
    final source = fromClause == null ? null : _importSource(fromClause);
    return jsast.ExportNamedDeclaration(
      specifiers: specifiers,
      source: source,
    );
  }

  // `export const/let/var …` / `export function …` / `export class …` — a
  // declaration export: the sole node child is the inner declaration, bridged
  // by the existing converter for its kind.
  if (kids.isEmpty) {
    _internal(node, 'export declaration: missing inner declaration');
  }
  final inner = kids.first;
  final jsast.Declaration decl;
  switch (inner.ruleName) {
    case 'lexical_declaration':
      decl = _convertLexicalDeclaration(inner);
    case 'variable_statement':
      decl = _convertVariableStatement(inner);
    case 'function_declaration':
    case 'generator_declaration':
      decl = _convertFunctionDeclaration(inner);
    case 'decorated_class_declaration':
      final innerKids = _nodeChildren(inner);
      if (innerKids.length == 1 &&
          innerKids[0].ruleName == 'class_declaration') {
        decl = _convertClassDeclaration(innerKids[0]);
      } else {
        _unsupported(inner);
      }
    case 'class_declaration':
      decl = _convertClassDeclaration(inner);
    default:
      _unsupported(inner);
  }
  return jsast.ExportNamedDeclaration(declaration: decl);
}

// =========================================================================
// Statements
// =========================================================================

jsast.Statement _convertStatement(ASTNode node) {
  // statement = block | variable_statement | lexical_declaration
  //           | empty_statement | expression_statement | if_statement
  //           | while_statement | do_while_statement | for_statement
  //           | for_in_statement | for_of_statement | for_await_of_statement
  //           | continue_statement | break_statement | return_statement
  //           | with_statement | switch_statement | labelled_statement
  //           | try_statement | throw_statement | debugger_statement
  //           | using_declaration | await_using_declaration ;
  final child = _soleNode(node);
  if (child == null) _internal(node, 'expected 1 child in statement');
  switch (child.ruleName) {
    case 'block':
      return jsast.Statement.blockStatement(_convertBlockStatement(child));
    case 'variable_statement':
      return jsast.DeclarationStatement(_convertVariableStatement(child));
    case 'lexical_declaration':
      return jsast.DeclarationStatement(_convertLexicalDeclaration(child));
    case 'empty_statement':
      return jsast.Statement.emptyStatement(const jsast.EmptyStatement());
    case 'expression_statement':
      return _convertExpressionStatement(child);
    case 'if_statement':
      return jsast.Statement.ifStatement(_convertIfStatement(child));
    case 'while_statement':
      return jsast.Statement.whileStatement(_convertWhileStatement(child));
    case 'do_while_statement':
      return jsast.Statement.doWhileStatement(_convertDoWhileStatement(child));
    case 'for_statement':
      return jsast.Statement.forStatement(_convertForStatement(child));
    case 'for_in_statement':
      return jsast.Statement.forInStatement(_convertForInStatement(child));
    case 'for_of_statement':
      return jsast.Statement.forOfStatement(_convertForOfStatement(child));
    case 'continue_statement':
      return jsast.Statement.continueStatement(
        _convertContinueStatement(child),
      );
    case 'break_statement':
      return jsast.Statement.breakStatement(_convertBreakStatement(child));
    case 'return_statement':
      return jsast.Statement.returnStatement(_convertReturnStatement(child));
    case 'switch_statement':
      return jsast.Statement.switchStatement(_convertSwitchStatement(child));
    case 'labelled_statement':
      return jsast.Statement.labeledStatement(_convertLabeledStatement(child));
    case 'throw_statement':
      return jsast.Statement.throwStatement(_convertThrowStatement(child));
    case 'try_statement':
      return jsast.Statement.tryStatement(_convertTryStatement(child));
    // debugger_statement = "debugger" SEMICOLON — no node children, so the
    // typed node is a bare marker.
    case 'debugger_statement':
      return jsast.Statement.debuggerStatement(const jsast.DebuggerStatement());
    // with_statement = "with" LPAREN expression RPAREN statement. The
    // atomic node + emitter + pass traversal handle it downstream, and
    // the renaming-soundness gate declines when a `with` is present —
    // so bridging it here is sound.
    case 'with_statement':
      return jsast.Statement.withStatement(_convertWithStatement(child));
    // Phase 2+ — not yet in the typed AST
    case 'for_await_of_statement':
    case 'using_declaration':
    case 'await_using_declaration':
      _unsupported(child);
    default:
      _internal(child, "unknown statement child rule '${child.ruleName}'");
  }
}

// -------------------------------------------------------------------------
// block
// -------------------------------------------------------------------------

jsast.BlockStatement _convertBlockStatement(ASTNode node) {
  // block = LBRACE { ( <declarations> | statement ) } RBRACE ;
  // Each Node child is a statement or a declaration.
  return jsast.BlockStatement(
    body: [for (final c in _nodeChildren(node)) _convertStatementListItem(c)],
  );
}

// -------------------------------------------------------------------------
// if_statement
// -------------------------------------------------------------------------

jsast.IfStatement _convertIfStatement(ASTNode node) {
  // if_statement = "if" LPAREN expression RPAREN statement [ "else" statement ]
  // Node children: [expression, statement] or [expression, statement, statement]
  final nodes = _nodeChildren(node);
  if (nodes.length < 2) {
    _internal(node, 'if_statement needs ≥2 node children');
  }
  final test = _convertExpression(nodes[0]);
  final consequent = _convertStatement(nodes[1]);
  final alternate = nodes.length >= 3 ? _convertStatement(nodes[2]) : null;
  return jsast.IfStatement(
    test: test,
    consequent: consequent,
    alternate: alternate,
  );
}

// -------------------------------------------------------------------------
// while_statement
// -------------------------------------------------------------------------

jsast.WhileStatement _convertWhileStatement(ASTNode node) {
  // while_statement = "while" LPAREN expression RPAREN statement
  // Node children: [expression, statement]
  final nodes = _nodeChildren(node);
  if (nodes.length < 2) {
    _internal(node, 'while_statement needs 2 node children');
  }
  return jsast.WhileStatement(
    test: _convertExpression(nodes[0]),
    body: _convertStatement(nodes[1]),
  );
}

jsast.DoWhileStatement _convertDoWhileStatement(ASTNode node) {
  // do_while_statement = "do" statement "while" LPAREN expression RPAREN [";"]
  // Node children (tokens filtered out): [statement, expression] — the body
  // comes first in source order, the test second. This is the mirror of
  // while_statement, which is [expression, statement].
  final nodes = _nodeChildren(node);
  if (nodes.length < 2) {
    _internal(node, 'do_while_statement needs 2 node children');
  }
  return jsast.DoWhileStatement(
    body: _convertStatement(nodes[0]),
    test: _convertExpression(nodes[1]),
  );
}

jsast.WithStatement _convertWithStatement(ASTNode node) {
  // with_statement = "with" LPAREN expression RPAREN statement.
  // Node children: [expression, statement] — the injected object first, the
  // body second. Structurally identical to `while_statement`; the difference
  // is purely semantic (`with` splices the object onto the scope chain), and
  // that semantics is handled downstream by the renaming-soundness gate
  // rather than here.
  final nodes = _nodeChildren(node);
  if (nodes.length < 2) {
    _internal(node, 'with_statement needs 2 node children');
  }
  return jsast.WithStatement(
    object: _convertExpression(nodes[0]),
    body: _convertStatement(nodes[1]),
  );
}

// -------------------------------------------------------------------------
// for_statement
// -------------------------------------------------------------------------

jsast.ForStatement _convertForStatement(ASTNode node) {
  // for_statement = "for" LPAREN
  //   [ ( "var" variable_declaration_list | expression ) ]
  //   SEMICOLON
  //   [ expression ]
  //   SEMICOLON
  //   [ expression ]
  //   RPAREN statement ;
  //
  // Walk children left-to-right, use SEMICOLON tokens as delimiters.
  // Node children: init? test? update? body
  // We'll scan by looking for SEMICOLON tokens and RPAREN.

  // Phase: 0=before first ;, 1=between ; and ;, 2=between ; and ),
  // 3=after ) (body)
  var phase = 0;
  final phaseNodes = <List<ASTNode>>[[], [], [], []];

  for (final child in node.children) {
    if (child is Token && child.value == ';') {
      if (phase < 2) phase += 1;
    } else if (child is Token && child.value == ')') {
      if (phase == 2) phase = 3;
    } else if (child is ASTNode) {
      phaseNodes[phase > 3 ? 3 : phase].add(child);
    }
  }

  // Phase 0: init — a `var` declaration list, a `let`/`const` binding list, or
  // a bare expression.
  jsast.ForInit? init;
  if (phaseNodes[0].isNotEmpty) {
    final n = phaseNodes[0].first;
    switch (n.ruleName) {
      case 'variable_declaration_list':
        init = jsast.ForInitDeclaration(
          _convertVarDeclList(n, jsast.VarKind.var_),
        );
      // `for (let/const i = 0; …)`. The grammar inlines the
      // lexical declaration into the for-header: the `let`/`const` keyword
      // is a direct Token child of the `for_statement` (so `_hasToken`
      // finds it), and the bindings are a bare `binding_list` node whose
      // children are `lexical_binding` nodes — the same shape
      // `_convertLexicalDeclaration` reads, so we reuse
      // `_convertVariableDeclarator` on them.
      case 'binding_list':
        final kind =
            _hasToken(node, 'const') ? jsast.VarKind.const_ : jsast.VarKind.let;
        init = jsast.ForInitDeclaration(
          jsast.VariableDeclaration(
            kind: kind,
            declarations: [
              for (final d in _nodeChildren(n)) _convertVariableDeclarator(d),
            ],
          ),
        );
      default:
        init = jsast.ForInitExpression(_convertExpression(n));
    }
  }

  // Phase 1: test
  final test =
      phaseNodes[1].isEmpty ? null : _convertExpression(phaseNodes[1].first);

  // Phase 2: update
  final update =
      phaseNodes[2].isEmpty ? null : _convertExpression(phaseNodes[2].first);

  // Phase 3: body
  var bodyNode = phaseNodes[3].isEmpty ? null : phaseNodes[3].first;
  bodyNode ??= _nodeChildren(node).isEmpty ? null : _nodeChildren(node).last;

  if (bodyNode == null) _internal(node, 'for_statement: missing body');

  return jsast.ForStatement(
    init: init,
    test: test,
    update: update,
    body: _convertStatement(bodyNode),
  );
}

jsast.ForInStatement _convertForInStatement(ASTNode node) {
  // for_in_statement = "for" LPAREN
  //   ( "var" variable_declaration | "let" binding_element
  //   | "const" binding_element | left_hand_side_expression )
  //   "in" expression RPAREN statement ;
  //
  // Walk children using the `in` and `)` tokens as phase delimiters:
  //   phase 0 = the left (before `in`); phase 1 = the right expression
  //   (between `in` and `)`); phase 2 = the body (after `)`). The
  //   `var`/`let`/`const` keyword (if present) appears as a phase-0 token.
  var phase = 0;
  jsast.VarKind? leftKind;
  final phaseNodes = <List<ASTNode>>[[], [], []];

  for (final child in node.children) {
    if (child is Token && phase == 0 && child.value == 'in') {
      phase = 1;
    } else if (child is Token && phase == 1 && child.value == ')') {
      phase = 2;
    } else if (child is Token && phase == 0) {
      switch (child.value) {
        case 'var':
          leftKind = jsast.VarKind.var_;
        case 'let':
          leftKind = jsast.VarKind.let;
        case 'const':
          leftKind = jsast.VarKind.const_;
      }
    } else if (child is ASTNode) {
      phaseNodes[phase > 2 ? 2 : phase].add(child);
    }
  }

  // Left: a binding (var/let/const) or an existing assignment target.
  if (phaseNodes[0].isEmpty) {
    _internal(node, 'for_in_statement: missing left');
  }
  final leftNode = phaseNodes[0].first;
  final jsast.ForInit left;
  final kind = leftKind;
  if (kind != null) {
    // A single declarator with no initializer. `_convertVariableDeclarator`
    // declines destructuring (`binding_pattern`) by throwing
    // unsupported-syntax. We additionally map any other conversion
    // failure to a graceful decline (whitespace-only fallback) rather
    // than a hard error, so an unrepresentable binding shape never
    // aborts compilation.
    jsast.VariableDeclarator declarator;
    try {
      declarator = _convertVariableDeclarator(leftNode);
    } on BridgeError {
      _unsupported(leftNode);
    }
    left = jsast.ForInitDeclaration(
      jsast.VariableDeclaration(kind: kind, declarations: [declarator]),
    );
  } else {
    left = jsast.ForInitExpression(_convertExpression(leftNode));
  }

  // Right: the enumerated expression.
  if (phaseNodes[1].isEmpty) {
    _internal(node, 'for_in_statement: missing right expression');
  }
  final right = _convertExpression(phaseNodes[1].first);

  // Body.
  if (phaseNodes[2].isEmpty) {
    _internal(node, 'for_in_statement: missing body');
  }
  final body = _convertStatement(phaseNodes[2].first);

  return jsast.ForInStatement(left: left, right: right, body: body);
}

jsast.ForOfStatement _convertForOfStatement(ASTNode node) {
  // for_of_statement = "for" LPAREN
  //   ( "var" variable_declaration | "let" binding_element
  //   | "const" binding_element | "using" binding_element
  //   | left_hand_side_expression )
  //   "of" assignment_expression RPAREN statement ;
  //
  // Structurally identical to for_in_statement, but the phase delimiter is
  // the `of` token (not `in`). A `using` binding declaration is not
  // represented — we decline it (graceful WHITESPACE_ONLY fallback).
  var phase = 0;
  jsast.VarKind? leftKind;
  var sawUsing = false;
  final phaseNodes = <List<ASTNode>>[[], [], []];

  for (final child in node.children) {
    if (child is Token && phase == 0 && child.value == 'of') {
      phase = 1;
    } else if (child is Token && phase == 1 && child.value == ')') {
      phase = 2;
    } else if (child is Token && phase == 0) {
      switch (child.value) {
        case 'var':
          leftKind = jsast.VarKind.var_;
        case 'let':
          leftKind = jsast.VarKind.let;
        case 'const':
          leftKind = jsast.VarKind.const_;
        case 'using':
          sawUsing = true;
      }
    } else if (child is ASTNode) {
      phaseNodes[phase > 2 ? 2 : phase].add(child);
    }
  }

  // `using` declarations are not modelled — decline gracefully.
  if (sawUsing) _unsupported(node);

  // Left: a binding (var/let/const) or an existing assignment target.
  if (phaseNodes[0].isEmpty) {
    _internal(node, 'for_of_statement: missing left');
  }
  final leftNode = phaseNodes[0].first;
  final jsast.ForInit left;
  final kind = leftKind;
  if (kind != null) {
    // A single declarator with no initializer. `_convertVariableDeclarator`
    // declines destructuring; any other unrepresentable shape is mapped
    // to a graceful decline rather than a hard error.
    jsast.VariableDeclarator declarator;
    try {
      declarator = _convertVariableDeclarator(leftNode);
    } on BridgeError {
      _unsupported(leftNode);
    }
    left = jsast.ForInitDeclaration(
      jsast.VariableDeclaration(kind: kind, declarations: [declarator]),
    );
  } else {
    left = jsast.ForInitExpression(_convertExpression(leftNode));
  }

  // Right: the iterable expression (an assignment_expression).
  if (phaseNodes[1].isEmpty) {
    _internal(node, 'for_of_statement: missing right expression');
  }
  final right = _convertExpression(phaseNodes[1].first);

  // Body.
  if (phaseNodes[2].isEmpty) {
    _internal(node, 'for_of_statement: missing body');
  }
  final body = _convertStatement(phaseNodes[2].first);

  return jsast.ForOfStatement(left: left, right: right, body: body);
}

// -------------------------------------------------------------------------
// continue / break / return / throw / switch / labeled
// -------------------------------------------------------------------------

jsast.ContinueStatement _convertContinueStatement(ASTNode node) {
  // continue_statement = "continue" [ NAME ] SEMICOLON ;
  // Token children: ["continue", optional_name, ";"]
  // We need the NAME token if present.
  jsast.Identifier? label;
  for (final c in node.children) {
    if (c is Token && c.value != 'continue' && c.value != ';') {
      label = jsast.Identifier(name: c.value);
      break;
    }
  }
  return jsast.ContinueStatement(label: label);
}

jsast.BreakStatement _convertBreakStatement(ASTNode node) {
  // break_statement = "break" [ NAME ] SEMICOLON ;
  jsast.Identifier? label;
  for (final c in node.children) {
    if (c is Token && c.value != 'break' && c.value != ';') {
      label = jsast.Identifier(name: c.value);
      break;
    }
  }
  return jsast.BreakStatement(label: label);
}

jsast.ReturnStatement _convertReturnStatement(ASTNode node) {
  // return_statement = "return" [ expression ] SEMICOLON ;
  final nodes = _nodeChildren(node);
  final expr = nodes.isEmpty ? null : _convertExpression(nodes.first);
  return jsast.ReturnStatement(argument: expr);
}

jsast.ThrowStatement _convertThrowStatement(ASTNode node) {
  // throw_statement = "throw" expression SEMICOLON ;
  final nodes = _nodeChildren(node);
  if (nodes.isEmpty) _internal(node, 'throw_statement: missing expression');
  return jsast.ThrowStatement(argument: _convertExpression(nodes.first));
}

jsast.SwitchStatement _convertSwitchStatement(ASTNode node) {
  // switch_statement = "switch" LPAREN expression RPAREN
  //   LBRACE { case_clause | default_clause } RBRACE ;
  final nodes = _nodeChildren(node);
  if (nodes.isEmpty) _internal(node, 'switch_statement: missing discriminant');
  final discriminant = _convertExpression(nodes.first);

  final cases = <jsast.SwitchCase>[];
  for (final n in nodes.skip(1)) {
    switch (n.ruleName) {
      case 'case_clause':
        cases.add(_convertCaseClause(n));
      case 'default_clause':
        cases.add(_convertDefaultClause(n));
    }
  }
  return jsast.SwitchStatement(discriminant: discriminant, cases: cases);
}

jsast.SwitchCase _convertCaseClause(ASTNode node) {
  // case_clause = "case" expression COLON { ( <declarations> | statement ) }
  final nodes = _nodeChildren(node);
  if (nodes.isEmpty) _internal(node, 'case_clause: missing test expression');
  final test = _convertExpression(nodes.first);
  final consequent = [
    for (final n in nodes.skip(1)) _convertStatementListItem(n),
  ];
  return jsast.SwitchCase(test: test, consequent: consequent);
}

jsast.SwitchCase _convertDefaultClause(ASTNode node) {
  // default_clause = "default" COLON { ( <declarations> | statement ) }
  final consequent = [
    for (final n in _nodeChildren(node)) _convertStatementListItem(n),
  ];
  return jsast.SwitchCase(consequent: consequent);
}

jsast.LabeledStatement _convertLabeledStatement(ASTNode node) {
  // labelled_statement = NAME COLON statement ;
  // Token children include the name; one Node child is the statement.
  String? labelVal;
  for (final c in node.children) {
    if (c is Token && c.value != ':') {
      labelVal = c.value;
      break;
    }
  }
  if (labelVal == null) {
    _internal(node, 'labelled_statement: missing label name');
  }
  final nodes = _nodeChildren(node);
  if (nodes.isEmpty) {
    _internal(node, 'labelled_statement: missing body statement');
  }
  return jsast.LabeledStatement(
    label: jsast.Identifier(name: labelVal),
    body: _convertStatement(nodes.first),
  );
}

// -------------------------------------------------------------------------
// try_statement / catch_clause
// -------------------------------------------------------------------------

jsast.TryStatement _convertTryStatement(ASTNode node) {
  // try_statement = "try" block ( catch_clause [ finally_clause ]
  //                             | finally_clause ) ;
  // Groups flatten, so the Node children are, in order: the try `block`,
  // then an optional `catch_clause` and/or `finally_clause`.
  final children = _nodeChildren(node);
  if (children.isEmpty || children.first.ruleName != 'block') {
    _internal(node, 'try_statement: missing try block');
  }
  final block = _convertBlockStatement(children.first);

  jsast.CatchClause? handler;
  jsast.BlockStatement? finalizer;
  for (final n in children.skip(1)) {
    switch (n.ruleName) {
      case 'catch_clause':
        handler = _convertCatchClause(n);
      case 'finally_clause':
        // finally_clause = "finally" block
        final fb =
            _firstWhereOrNull(_nodeChildren(n), (c) => c.ruleName == 'block');
        if (fb == null) _internal(n, 'finally_clause: missing block');
        finalizer = _convertBlockStatement(fb);
    }
  }

  return jsast.TryStatement(
    block: block,
    handler: handler,
    finalizer: finalizer,
  );
}

jsast.CatchClause _convertCatchClause(ASTNode node) {
  // catch_clause = "catch" [ LPAREN NAME RPAREN ] block ;
  // The grammar restricts the binding to a simple NAME (no destructuring),
  // so the optional param is the single token that is neither the `catch`
  // keyword nor a paren. Missing ⇒ the ES2019 optional-catch-binding form
  // `catch { … }`.
  jsast.Identifier? param;
  for (final c in node.children) {
    if (c is Token && c.value != 'catch' && c.value != '(' && c.value != ')') {
      param = jsast.Identifier(name: c.value);
      break;
    }
  }
  final bodyNode =
      _firstWhereOrNull(_nodeChildren(node), (c) => c.ruleName == 'block');
  if (bodyNode == null) _internal(node, 'catch_clause: missing body block');
  return jsast.CatchClause(
      param: param, body: _convertBlockStatement(bodyNode));
}

// -------------------------------------------------------------------------
// expression_statement
// -------------------------------------------------------------------------

jsast.Statement _convertExpressionStatement(ASTNode node) {
  // expression_statement = expression SEMICOLON ;
  final nodes = _nodeChildren(node);
  if (nodes.isEmpty) {
    _internal(node, 'expression_statement: missing expression');
  }
  final expr = _convertExpression(nodes.first);
  return jsast.Statement.expressionStatement(
    jsast.ExpressionStatement(expression: expr),
  );
}

// =========================================================================
// Variable declarations
// =========================================================================

jsast.VariableDeclaration _convertVariableStatement(ASTNode node) {
  // variable_statement = "var" variable_declaration_list SEMICOLON ;
  // One Node child: variable_declaration_list
  final nodes = _nodeChildren(node);
  if (nodes.isEmpty) {
    _internal(node, 'variable_statement: missing declaration list');
  }
  return _convertVarDeclList(nodes.first, jsast.VarKind.var_);
}

jsast.VariableDeclaration _convertVarDeclList(
  ASTNode node,
  jsast.VarKind kind,
) {
  // variable_declaration_list = variable_declaration { COMMA variable_declaration }
  // All Node children are variable_declaration.
  return jsast.VariableDeclaration(
    kind: kind,
    declarations: [
      for (final d in _nodeChildren(node)) _convertVariableDeclarator(d),
    ],
  );
}

jsast.VariableDeclarator _convertVariableDeclarator(ASTNode node) {
  // variable_declaration = ( NAME | binding_pattern ) [ EQUALS assignment_expression ]
  // OR: lexical_binding = ( NAME | binding_pattern ) [ EQUALS assignment_expression ]
  //
  // In both cases: first token or node is the binding name; optional
  // second node is the initializer expression.

  // Destructuring binding patterns (`var [a, b] = c`, `let {p, q} = o`,
  // `const [x] = y`) are not yet supported by the typed bridge (Phase 2).
  // DECLINE GRACEFULLY here — throw unsupported so the CLI falls back to
  // WHITESPACE_ONLY and still emits valid output (the same way spread,
  // optional chaining, `new`, etc. are declined).
  //
  // This check MUST come before the NAME lookup below. A binding pattern is
  // a `binding_pattern` *node* with no NAME *token* among the declarator's
  // direct children, so the lookup yields null and the missing-name error
  // would abort the WHOLE compile with a hard error instead of declining.
  for (final c in node.children) {
    if (c is ASTNode && c.ruleName == 'binding_pattern') {
      _unsupported(c);
    }
  }

  // Find the NAME token (the binding identifier).
  String? idName;
  for (final c in node.children) {
    if (c is Token && c.value != '=') {
      idName = c.value;
      break;
    }
  }
  if (idName == null) {
    _internal(node, 'variable declarator: missing name');
  }

  // Find the initializer: the expression node child.
  final nodes = _nodeChildren(node);
  jsast.Expression? initExpr;
  if (nodes.isNotEmpty) {
    final n = nodes.first;
    if (n.ruleName == 'assignment_expression' ||
        n.ruleName.contains('expression')) {
      initExpr = _convertExpression(n);
    }
  }

  return jsast.VariableDeclarator(
    id: jsast.IdentifierBinding(jsast.Identifier(name: idName)),
    init: initExpr,
  );
}

jsast.VariableDeclaration _convertLexicalDeclaration(ASTNode node) {
  // lexical_declaration = ( "let" | "const" ) binding_list SEMICOLON ;
  // binding_list = lexical_binding { COMMA lexical_binding }
  final tokVals = _tokenVals(node);
  final kind =
      tokVals.contains('let') ? jsast.VarKind.let : jsast.VarKind.const_;
  // Node child is binding_list
  final nodes = _nodeChildren(node);
  if (nodes.isEmpty) {
    _internal(node, 'lexical_declaration: missing binding_list');
  }

  // binding_list node children are lexical_binding nodes.
  return jsast.VariableDeclaration(
    kind: kind,
    declarations: [
      for (final d in _nodeChildren(nodes.first)) _convertVariableDeclarator(d),
    ],
  );
}

// =========================================================================
// Function declaration
// =========================================================================

jsast.FunctionDeclaration _convertFunctionDeclaration(ASTNode node) {
  // function_declaration  = "function"     NAME LPAREN [ formal_parameters ] RPAREN
  //                         LBRACE function_body RBRACE ;
  // generator_declaration = "function" "*" NAME LPAREN [ formal_parameters ] RPAREN
  //                         LBRACE function_body RBRACE ;
  // Token children include "function", (optional "*"), NAME, "(", ")", "{", "}"
  // Node children: optional formal_parameters, then function_body
  //
  // The two rules share this converter: a `*` token marks a generator.
  // We skip it during name extraction and record it in the
  // `generator` flag so the emitter re-prints `function*`.

  // Extract function name from token children (skip "function" and the
  // generator "*").
  const skip = {'function', '*', '(', ')', '{', '}'};
  String? name;
  for (final c in node.children) {
    if (c is Token && !skip.contains(c.value)) {
      name = c.value;
      break;
    }
  }
  if (name == null) _internal(node, 'function_declaration: missing name');

  final nodes = _nodeChildren(node);
  var params = <jsast.FunctionParam>[];
  ASTNode? bodyNode;

  for (final n in nodes) {
    switch (n.ruleName) {
      case 'formal_parameters':
        params = _convertFormalParameters(n);
      case 'function_body':
        bodyNode = n;
    }
  }

  final body = bodyNode == null
      ? const jsast.BlockStatement()
      : _convertFunctionBody(bodyNode);

  return jsast.FunctionDeclaration(
    id: jsast.Identifier(name: name),
    params: params,
    body: body,
    generator: _hasToken(node, '*'),
    isAsync: false,
  );
}

jsast.FunctionExpression _convertFunctionExpression(ASTNode node) {
  // function_expression  = "function"     [ NAME ] LPAREN [ formal_parameters ] RPAREN
  //                        LBRACE function_body RBRACE ;
  // generator_expression = "function" "*" [ NAME ] LPAREN [ formal_parameters ] RPAREN
  //                        LBRACE function_body RBRACE ;
  // Structurally identical to `function_declaration` (see above) with ONE
  // difference: the NAME is OPTIONAL. `function () {}` is anonymous;
  // `function f () {}` in value position binds `f` only inside its own body
  // (a body-local self-reference for recursion), never in the enclosing
  // scope. So a missing name is NOT an error here — it's the common case.
  // As with declarations, a `*` marks a generator expression:
  // skip it during name extraction and record it in `generator`.
  final isAsync = _hasToken(node, 'async');
  const skip = {'async', 'function', '*', '(', ')', '{', '}'};
  String? name;
  for (final c in node.children) {
    if (c is Token && !skip.contains(c.value)) {
      name = c.value;
      break;
    }
  }

  final nodes = _nodeChildren(node);
  var params = <jsast.FunctionParam>[];
  ASTNode? bodyNode;

  for (final n in nodes) {
    switch (n.ruleName) {
      case 'formal_parameters':
        params = _convertFormalParameters(n);
      case 'function_body':
        bodyNode = n;
    }
  }

  final body = bodyNode == null
      ? const jsast.BlockStatement()
      : _convertFunctionBody(bodyNode);

  return jsast.FunctionExpression(
    id: name == null ? null : jsast.Identifier(name: name),
    params: params,
    body: body,
    generator: _hasToken(node, '*'),
    isAsync: isAsync,
  );
}

// ---------------------------------------------------------------------
// ClassExpression / ClassDeclaration
// ---------------------------------------------------------------------

/*
 * The parse-tree shape (confirmed by dumping the grammar parser's
 * output) is a *flat* child list:
 *
 * ```text
 *   class_expression = [ Token("class"),
 *                        Token(NAME)?,        // the class name, if any
 *                        Node(class_heritage)?,
 *                        Node(class_body) ]
 * ```
 *
 * - **Name.** The single direct-child `Token` other than the `class` keyword
 *   is the class name. It is null for an anonymous `class {}` /
 *   `class extends B {}` and non-null for a named `class C {}`. (Every other
 *   token lives *inside* the `class_heritage` / `class_body` child nodes, so a
 *   scan of the class node's own token children never confuses them.)
 * - **Heritage.** `class_heritage = [ Token("extends"), <operand> ]`. The
 *   operand is either a bare `Token(NAME)` (for `extends B`) or a
 *   `Node(left_hand_side_expression)` (for `extends ns.B`). We convert a
 *   child node with [_convertExpression]; a lone NAME token becomes an
 *   [jsast.Identifier]. Anything else (e.g. the grammar flattens
 *   `extends mix(B)` into two ambiguous NAME tokens) DECLINES via
 *   unsupported-syntax rather than risk mis-reading the super-class.
 * - **Body.** `class_body`'s `class_element` children each become one
 *   [jsast.ClassMember] via [_convertClassElement].
 */
jsast.ClassExpression _convertClassExpression(ASTNode node) {
  // Name: the only direct-child token that is not the `class` keyword.
  String? name;
  for (final c in node.children) {
    if (c is Token && c.value != 'class') {
      name = c.value;
      break;
    }
  }
  final id = name == null ? null : jsast.Identifier(name: name);

  // Heritage (`extends <operand>`), if present.
  jsast.Expression? superClass;
  final heritage = _firstWhereOrNull(
    _nodeChildren(node),
    (n) => n.ruleName == 'class_heritage',
  );
  if (heritage != null) {
    superClass = _convertClassHeritage(heritage);
  }

  // Body: iterate `class_element` children of the `class_body` node.
  final bodyNode = _firstWhereOrNull(
    _nodeChildren(node),
    (n) => n.ruleName == 'class_body',
  );
  if (bodyNode == null) _internal(node, 'class_expression: missing class_body');

  final body = <jsast.ClassMember>[];
  for (final el in _nodeChildren(bodyNode)) {
    if (el.ruleName == 'class_element') {
      body.add(_convertClassElement(el));
    }
  }

  return jsast.ClassExpression(id: id, superClass: superClass, body: body);
}

/*
 * The **statement** form (`class C { … }`). The parse-tree shape is the
 * *same flat child list* as `class_expression`, with **one difference:
 * the name is required**:
 *
 * ```text
 *   class_declaration = [ Token("class"),
 *                         Token(NAME),          // REQUIRED — a declaration binds a name
 *                         Node(class_heritage)?,
 *                         Node(class_body) ]
 * ```
 *
 * Heritage and body reuse [_convertClassHeritage] and
 * [_convertClassElement] unchanged — only the name handling differs: a
 * missing name DECLINES (safe WHITESPACE_ONLY fallback) rather than
 * fabricating an empty id.
 */
jsast.ClassDeclaration _convertClassDeclaration(ASTNode node) {
  // Name: the required class name — the single direct-child token that is not
  // the `class` keyword. Unlike `class_expression` (optional id), a *missing*
  // name here DECLINES: a class declaration with no name is not valid syntax
  // this slice represents.
  String? name;
  for (final c in node.children) {
    if (c is Token && c.value != 'class') {
      name = c.value;
      break;
    }
  }
  if (name == null) _unsupported(node);

  // Heritage (`extends <operand>`), if present — same converter as the
  // expression form.
  jsast.Expression? superClass;
  final heritage = _firstWhereOrNull(
    _nodeChildren(node),
    (n) => n.ruleName == 'class_heritage',
  );
  if (heritage != null) {
    superClass = _convertClassHeritage(heritage);
  }

  // Body: iterate `class_element` children of the `class_body` node — same
  // converter as the expression form.
  final bodyNode = _firstWhereOrNull(
    _nodeChildren(node),
    (n) => n.ruleName == 'class_body',
  );
  if (bodyNode == null) {
    _internal(node, 'class_declaration: missing class_body');
  }

  final body = <jsast.ClassMember>[];
  for (final el in _nodeChildren(bodyNode)) {
    if (el.ruleName == 'class_element') {
      body.add(_convertClassElement(el));
    }
  }

  return jsast.ClassDeclaration(
    id: jsast.Identifier(name: name),
    superClass: superClass,
    body: body,
  );
}

/// Convert a `class_heritage` (`extends <operand>`) node into the super-class
/// [jsast.Expression].
jsast.Expression _convertClassHeritage(ASTNode node) {
  // Prefer a child *node* operand (`extends ns.B` → left_hand_side_expression).
  final nodes = _nodeChildren(node);
  if (nodes.isNotEmpty) {
    return _convertExpression(nodes.first);
  }
  // Otherwise a lone NAME token (`extends B`). Exactly one non-`extends`
  // token is a clean identifier; anything else (the grammar's flattened
  // `extends mix(B)` yields several tokens) is ambiguous — DECLINE.
  final names = <String>[];
  for (final c in node.children) {
    if (c is Token && c.value != 'extends') {
      names.add(c.value);
    }
  }
  if (names.length == 1) {
    return jsast.Identifier(name: names[0]);
  }
  _unsupported(node);
}

/*
 * Convert one `class_element` into a [jsast.ClassMember].
 *
 * ```text
 *   class_element = [ Token("static")? , Node(method_definition) , Token(";") ]
 *                 | Node(class_field_declaration)
 *                 | …declined shapes (async_method, private, static_block, ;)
 * ```
 *
 * A *method* member is `[Token("static")?, method_definition, ";"]` — a leading
 * bare `Token("static")` marks it static; the `method_definition` child carries
 * the rest. A *field* member is a single `class_field_declaration` node that
 * carries its **own** `static` token internally (the grammar does NOT hoist a
 * field's `static` to the `class_element` level, unlike a method's), so the
 * `isStatic` scanned here stays `false` for a field and
 * [_convertClassField] reads the field's own modifier.
 *
 * **`async` lives here, not on `method_definition`.** The grammar attaches an
 * `async` method's `async` keyword to the *`class_element`* (`async m(){}` →
 * `[Token("async"), method_definition]`), unlike the generator `*`, which sits
 * inside `method_definition`. An `async` member carries semantics this slice
 * does not model, so any `class_element` token other than `static` DECLINES —
 * otherwise the `async` would be silently dropped, a semantics-changing
 * miscompile.
 */
jsast.ClassMember _convertClassElement(ASTNode node) {
  // A `class_element` carries at most one *word* modifier — `static` (which
  // we model) or `async` (which we do not). It may also carry a benign
  // separator `;` (a stray semicolon between members). Inspect only the
  // identifier/keyword tokens: `static` sets the flag; any *other* word
  // modifier declines (so `async` is never silently dropped). Punctuation
  // such as `;` is ignored.
  var isStatic = false;
  for (final c in node.children) {
    if (c is Token && (c.type == 'NAME' || c.type == 'KEYWORD')) {
      if (c.value == 'static') {
        isStatic = true;
      } else {
        _unsupported(node);
      }
    }
  }
  // The member itself is a *single* child node. Four shapes are modelled:
  // a plain `method_definition` (→ [jsast.MethodMember]), a
  // `class_field_declaration` (→ [jsast.FieldMember]), a
  // `static_block` (→ [jsast.StaticBlockMember]), and a
  // `private_method_definition` (→ [jsast.MethodMember] with a private key).
  // The grammar's `async_method` node is a form this slice
  // does not represent, so it DECLINES (safe WHITESPACE_ONLY fallback).
  //
  // A `static_block` — and a `private_method_definition` — carry their own
  // leading `Token("static")` *inside* the node (not on the `class_element`),
  // so the modifier loop above never sees it: `isStatic` from `class_element`
  // stays false and each arm reads `static` from inside the member node.
  final members = _nodeChildren(node);
  if (members.isEmpty) _internal(node, 'class_element: empty');
  final member = members.first;
  switch (member.ruleName) {
    case 'method_definition':
      return jsast.MethodMember(
        _convertMethodDefinition(member, isStatic),
      );
    case 'class_field_declaration':
      return jsast.FieldMember(_convertClassField(member));
    case 'static_block':
      return jsast.StaticBlockMember(_convertStaticBlock(member));
    case 'private_method_definition':
      return jsast.MethodMember(_convertPrivateMethodDefinition(member));
    default:
      _unsupported(member);
  }
}

/// Convert a `static_block` node into a [jsast.BlockStatement] — a class
/// static-initialization block `static { … }`.
///
/// ```text
///   static_block = [ Token("static"), Token("{"),
///                    Node(statement)*,
///                    Token("}") ]
/// ```
///
/// The block body is exactly a statement list — the *same* shape as a plain
/// `{ … }` [_convertBlockStatement] — so each child statement or
/// declaration node is lowered by [_convertStatementListItem].
/// Tokens (`static`, the braces) are ignored by [_nodeChildren], so the
/// leading `static` needs no special handling. An empty block (`static {}`)
/// yields an empty `body`.
jsast.BlockStatement _convertStaticBlock(ASTNode node) {
  return jsast.BlockStatement(
    body: [for (final c in _nodeChildren(node)) _convertStatementListItem(c)],
  );
}

/// If a class-member node carries a bare **private-name** token (`#x`),
/// lower it to a [jsast.PrivateNameKey]; otherwise return null.
///
/// A private name lexes as a token whose `type` discriminant is
/// `PRIVATE_NAME` and whose `value` **includes** the leading `#`
/// (e.g. `"#x"`) — unlike a `property_name` node, it is a direct token
/// child of the `class_field_declaration` / `private_method_definition`
/// node. The stored [jsast.PrivateName.name] omits the `#` (mirroring
/// [jsast.Identifier]), so we strip it here; the emitter re-adds it.
jsast.PropertyKey? _privateNameKey(ASTNode node) {
  for (final c in node.children) {
    if (c is Token && c.type == 'PRIVATE_NAME') {
      final raw = c.value;
      final name = raw.startsWith('#') ? raw.substring(1) : raw;
      return jsast.PrivateNameKey(jsast.PrivateName(name: name));
    }
  }
  return null;
}

/*
 * Convert a `class_field_declaration` node into a [jsast.PropertyDefinition] —
 * a class field `[static] key [= initializer] ;`.
 *
 * ```text
 *   class_field_declaration = [ Token("static")? ,
 *                               (Node(property_name) | Token(PRIVATE_NAME)) ,
 *                               [ Token("="), Node(assignment_expression) ]? ,
 *                               Token(";") ]
 * ```
 *
 * - **`static`** is a bare leading `Token("static")` *inside* this node (unlike
 *   a method's `static`, which sits one level up on the `class_element`).
 * - **key** reuses [_convertPropertyKey] — the *same* `property_name` node a
 *   method key uses, so identifier / string / numeric keys all work, and a
 *   computed `[expr]` key lowers to [jsast.ExpressionKey] with
 *   `computed: true`.
 * - **initializer** is the optional `assignment_expression`; a bare field
 *   (`y;`) has none and maps to `value: null`.
 *
 * A **private** field (`#x`) is a bare `PRIVATE_NAME` token with no
 * `property_name` node. [_privateNameKey] detects it and lowers it to a
 * [jsast.PrivateNameKey]; an ordinary keyed field is unchanged.
 */
jsast.PropertyDefinition _convertClassField(ASTNode node) {
  // `static` — a bare NAME token before the `property_name` node.
  var isStatic = false;
  for (final c in node.children) {
    if (c is ASTNode && c.ruleName == 'property_name') break;
    if (c is Token && c.value == 'static') isStatic = true;
  }

  // key — normally the `property_name` node. A **private** field (`#x`) instead
  // carries a bare `PRIVATE_NAME` token as a direct child (no `property_name`
  // node), so we detect that first and lower it to [jsast.PrivateNameKey].
  // An ordinary field falls through to `property_name`.
  jsast.PropertyKey key;
  final privateKey = _privateNameKey(node);
  if (privateKey != null) {
    key = privateKey;
  } else {
    final keyNode = _firstWhereOrNull(
      _nodeChildren(node),
      (n) => n.ruleName == 'property_name',
    );
    if (keyNode == null) _unsupported(node);
    key = _convertPropertyKey(keyNode);
  }

  // initializer — the optional `assignment_expression` after `=`. A bare field
  // has none → `value: null`.
  final valueNode = _firstWhereOrNull(
    _nodeChildren(node),
    (n) => n.ruleName == 'assignment_expression',
  );
  final value = valueNode == null ? null : _convertExpression(valueNode);

  // A computed key `[expr]` bridges to [jsast.ExpressionKey],
  // so the `computed` flag tracks exactly that variant.
  final computed = key is jsast.ExpressionKey;
  return jsast.PropertyDefinition(
    key: key,
    value: value,
    computed: computed,
    isStatic: isStatic,
  );
}

/*
 * Convert a `method_definition` node into a [jsast.MethodDefinition].
 *
 * ```text
 *   method_definition = [ (Token("get") | Token("set"))?,    // accessor kind
 *                         Node(property_name),                // the key
 *                         Token("("),
 *                         Node(formal_parameters | formal_parameter)*,
 *                         Token(")"),
 *                         Token("{"), Node(function_body)?, Token("}") ]
 * ```
 *
 * **Modifier tokens precede the `property_name` node.** `get` / `set` mark an
 * accessor; a `*` marks a **generator method** (`*gen(){}`) by setting the
 * `value`'s `generator` flag so the emitter re-prints the `*` (`yield` inside
 * the body is already a modelled `YieldExpression`, and a generator's
 * `FunctionExpression` value flows through every pass exactly like a top-level
 * `function*`). A key literally named `get` (`get(){}`) parses with the
 * `property_name` node *first* — no leading accessor token — so it is
 * correctly an ordinary [jsast.MethodKind.method]. (An `async` method is a
 * *separate* grammar node, `async_method`, declined one level up in
 * [_convertClassElement], so `async` never reaches here.)
 *
 * **`constructor`.** A non-static, non-accessor method whose key is the plain
 * identifier `constructor` is [jsast.MethodKind.constructor] — the emitter and
 * the rename-properties pass treat it specially (never renamed).
 *
 * **Params.** A single parameter parses as a direct `formal_parameter` child;
 * two or more parse under a `formal_parameters` wrapper (mirroring the two
 * grammar shapes). Both are collected.
 */
jsast.MethodDefinition _convertMethodDefinition(ASTNode node, bool isStatic) {
  // Collect the modifier tokens that appear *before* the property_name node.
  var sawGet = false;
  var sawSet = false;
  var sawStar = false;
  var sawAsync = false;
  for (final c in node.children) {
    if (c is ASTNode && c.ruleName == 'property_name') break;
    if (c is Token) {
      switch (c.value) {
        case 'get':
          sawGet = true;
        case 'set':
          sawSet = true;
        case '*':
          sawStar = true;
        case 'async':
          sawAsync = true;
      }
    }
  }

  // A generator method (`*gen(){}`) is bridged: `sawStar` sets
  // the value's `generator` flag below and the emitter re-prints the `*`. No
  // decline is needed — `yield` inside the body is a modelled `YieldExpression`
  // and a generator `FunctionExpression` flows through every pass exactly like
  // a top-level `function*`.

  final keyNode = _firstWhereOrNull(
    _nodeChildren(node),
    (n) => n.ruleName == 'property_name',
  );
  if (keyNode == null) {
    _internal(node, 'method_definition: missing property_name');
  }
  // `_convertPropertyKey` lowers a computed `[expr]` key to
  // [jsast.ExpressionKey]; the `computed` flag is set below.
  final key = _convertPropertyKey(keyNode);

  final jsast.MethodKind kind;
  if (sawGet) {
    kind = jsast.MethodKind.get;
  } else if (sawSet) {
    kind = jsast.MethodKind.set;
  } else if (!isStatic &&
      !sawStar &&
      !sawAsync &&
      key is jsast.IdentifierKey &&
      key.identifier.name == 'constructor') {
    // `*constructor(){}` is a SyntaxError in real JS — a generator is never a
    // constructor, so a stray `*` guards the `constructor` classification.
    kind = jsast.MethodKind.constructor;
  } else {
    kind = jsast.MethodKind.method;
  }

  // Params: a lone `formal_parameter` (single param) OR a `formal_parameters`
  // wrapper (two or more). Collect whichever the grammar produced.
  final params = <jsast.FunctionParam>[];
  for (final n in _nodeChildren(node)) {
    switch (n.ruleName) {
      case 'formal_parameters':
        params.addAll(_convertFormalParameters(n));
      case 'formal_parameter':
        params.add(_convertFormalParameter(n));
    }
  }

  // Body: the `function_body` node, or an empty block for `m(){}`.
  final bodyNode = _firstWhereOrNull(
    _nodeChildren(node),
    (n) => n.ruleName == 'function_body',
  );
  final body = bodyNode == null
      ? const jsast.BlockStatement()
      : _convertFunctionBody(bodyNode);

  // A computed key `[expr]` bridges to [jsast.ExpressionKey],
  // so the `computed` flag tracks exactly that variant.
  final computed = key is jsast.ExpressionKey;
  return jsast.MethodDefinition(
    key: key,
    kind: kind,
    value: jsast.FunctionExpression(
      params: params,
      body: body,
      // `*gen(){}` → a generator method; the emitter re-prints the `*`.
      generator: sawStar,
      isAsync: sawAsync,
    ),
    computed: computed,
    isStatic: isStatic,
  );
}

/*
 * Convert a `private_method_definition` node into a [jsast.MethodDefinition]
 * whose key is a [jsast.PrivateNameKey] — a private class method `#m(){}`.
 *
 * This slice models the **plain** method, the **get / set accessor**, and the
 * **generator** (`*#m(){}`) forms (each optionally `static`) — `#m(){}`,
 * `get #x(){}`, `set #x(v){}`, `*#g(){}`. Only the private *async*
 * form (`async #m(){}`) still DECLINES via unsupported-syntax (safe
 * WHITESPACE_ONLY fallback), never a mis-emit — `await` is not yet modelled.
 *
 * Two shape differences from a public `method_definition`:
 * - the key is a bare `PRIVATE_NAME` token (`#m`), lowered by
 *   [_privateNameKey] exactly as a private *field* key is — never a
 *   `property_name` node; and
 * - the `static` modifier lives *inside* this node, not on the enclosing
 *   `class_element`, so it is read here.
 *
 * A private name can never be the `constructor` (`#constructor` is a
 * SyntaxError), so the kind is a plain [jsast.MethodKind.method] or the
 * [jsast.MethodKind.get] / [jsast.MethodKind.set] accessor. Params and body
 * reuse the shared [_convertFormalParameters] / [_convertFormalParameter] /
 * [_convertFunctionBody], mirroring [_convertMethodDefinition].
 */
jsast.MethodDefinition _convertPrivateMethodDefinition(ASTNode node) {
  // Read `static`, the `get` / `set` accessor keyword, and the `*` generator
  // marker (inside this node); decline only the `async` form this slice does
  // not model. All of `static` / `get` / `set` / `*` / `async` precede the
  // PRIVATE_NAME as direct token children (params live under
  // `formal_parameter(s)` *nodes*, so a parameter literally named `get` cannot
  // be confused for the modifier).
  var isStatic = false;
  var sawGet = false;
  var sawSet = false;
  var sawStar = false;
  var decline = false;
  for (final c in node.children) {
    if (c is Token) {
      switch (c.value) {
        case 'static':
          isStatic = true;
        case 'get':
          sawGet = true;
        case 'set':
          sawSet = true;
        case '*':
          sawStar = true;
        case 'async':
          decline = true;
      }
    }
  }
  if (decline) _unsupported(node);

  final key = _privateNameKey(node);
  if (key == null) {
    _internal(node, 'private_method_definition: missing PRIVATE_NAME');
  }

  // Params: a lone `formal_parameter` OR a `formal_parameters` wrapper.
  final params = <jsast.FunctionParam>[];
  for (final n in _nodeChildren(node)) {
    switch (n.ruleName) {
      case 'formal_parameters':
        params.addAll(_convertFormalParameters(n));
      case 'formal_parameter':
        params.add(_convertFormalParameter(n));
    }
  }

  // Body: the `function_body` node, or an empty block for `#m(){}`.
  final bodyNode = _firstWhereOrNull(
    _nodeChildren(node),
    (n) => n.ruleName == 'function_body',
  );
  final body = bodyNode == null
      ? const jsast.BlockStatement()
      : _convertFunctionBody(bodyNode);

  // A private name can never be the `constructor` (`#constructor` is a
  // SyntaxError), so the only kinds are the plain method and the get/set
  // accessors.
  final jsast.MethodKind kind;
  if (sawGet) {
    kind = jsast.MethodKind.get;
  } else if (sawSet) {
    kind = jsast.MethodKind.set;
  } else {
    kind = jsast.MethodKind.method;
  }

  return jsast.MethodDefinition(
    key: key,
    kind: kind,
    value: jsast.FunctionExpression(
      params: params,
      body: body,
      // `*#g(){}` → a private generator method; the emitter reprints the `*`.
      generator: sawStar,
      isAsync: false,
    ),
    computed: false,
    isStatic: isStatic,
  );
}

// ---------------------------------------------------------------------
// YieldExpression / AwaitExpression
// ---------------------------------------------------------------------

/*
 * Convert a `yield_expression` grammar node into a [jsast.YieldExpression].
 *
 * The parse tree has one of three shapes:
 *
 * ```text
 *   yield       yield_expression = [ Token("yield") ]
 *   yield x     yield_expression = [ Token("yield"),            Node(assignment_expression) ]
 *   yield* xs   yield_expression = [ Token("yield"), Token("*"), Node(assignment_expression) ]
 * ```
 *
 * So `delegate` is simply "does the node carry a `*` token", and the operand
 * is the optional child *node* (`_nodeChildren` skips the `yield` / `*`
 * tokens).
 */
jsast.Expression _convertYieldExpression(ASTNode node) {
  final delegate = _hasToken(node, '*');
  final nodes = _nodeChildren(node);
  final argument = nodes.isEmpty ? null : _convertExpression(nodes.first);
  return jsast.YieldExpression(delegate: delegate, argument: argument);
}

/// Convert an `await_expression` grammar node into a [jsast.AwaitExpression].
///
/// ```text
///   await_expression = "await" unary_expression ;
/// ```
jsast.Expression _convertAwaitExpression(ASTNode node) {
  final nodes = _nodeChildren(node);
  if (nodes.isEmpty) _internal(node, 'await_expression: missing operand');
  return jsast.AwaitExpression(argument: _convertExpression(nodes.first));
}

// ---------------------------------------------------------------------
// ArrowFunctionExpression
// ---------------------------------------------------------------------

/*
 * Convert an `arrow_function` grammar node into a
 * [jsast.ArrowFunctionExpression].
 *
 * ```text
 *   arrow_function   = arrow_parameters ARROW concise_body ;
 *   arrow_parameters = NAME | LPAREN [ formal_parameters ] RPAREN ;
 *   concise_body     = assignment_expression | LBRACE function_body RBRACE ;
 * ```
 *
 * Async arrows (`async x => x`) parse under the separate
 * `async_arrow_function` rule; both share this converter with the
 * `isAsync` flag.
 */
jsast.ArrowFunctionExpression _convertArrowFunction(
  ASTNode node,
  bool isAsync,
) {
  final children = _nodeChildren(node);

  var params = <jsast.FunctionParam>[];
  jsast.ArrowBody? body;

  for (final n in children) {
    switch (n.ruleName) {
      case 'arrow_parameters':
        params = _convertArrowParameters(n);
      case 'concise_body':
        body = _convertConciseBody(n);
    }
  }

  if (body == null) _internal(node, 'arrow_function: missing concise_body');
  var resolvedBody = body;

  // The `{` after `=>` ambiguity: the grammar buckets the braces of BOTH a
  // block body `=> {…}` and a parenthesised object body `=> ({…})` as an
  // `object_literal`, so either reaches us as a
  // `ConciseBody(ObjectExpression)`. Per the ES spec a `{`
  // immediately after `=>` ALWAYS opens a **block** body — an object-literal
  // expression body MUST be parenthesised. We disambiguate by the
  // concise_body's leftmost token: a bare block body leads with `{`, a
  // parenthesised object body leads with `(`.
  final b = resolvedBody;
  if (b is jsast.ConciseBody && b.expression is jsast.ObjectExpression) {
    final obj = b.expression as jsast.ObjectExpression;
    final conciseBody = _firstWhereOrNull(
      children,
      (n) => n.ruleName == 'concise_body',
    );
    final leadsWithBrace =
        conciseBody != null && _leftmostToken(conciseBody) == '{';
    if (leadsWithBrace) {
      // Bare `=> {…}` — a BLOCK body per the ES spec.
      if (obj.properties.isEmpty) {
        // `=> {}` is an EMPTY block body.
        resolvedBody = const jsast.BlockBody(jsast.BlockStatement());
      } else {
        // `=> {a:1}` — a non-empty block the grammar mis-bucketed as
        // an object; its contents would need re-parsing as statements,
        // so DECLINE (safe WHITESPACE_ONLY), never a mis-emit.
        _unsupported(node);
      }
    }
    // Otherwise the body leads with `(` — a genuine **parenthesised
    // object expression body** `=> ({…})`. Keep `body` as a
    // `ConciseBody(ObjectExpression)`: the emitter re-wraps the
    // object literal in parens so it is never misread as a block.
  }

  return jsast.ArrowFunctionExpression(
    params: params,
    body: resolvedBody,
    isAsync: isAsync,
  );
}

/// `arrow_parameters = NAME | LPAREN [ formal_parameters ] RPAREN`.
///
/// A parenthesised list wraps a `formal_parameters` node; a single bare
/// identifier is just a `NAME` token (no wrapper); `()` has neither.
List<jsast.FunctionParam> _convertArrowParameters(ASTNode node) {
  for (final c in node.children) {
    if (c is ASTNode && c.ruleName == 'formal_parameters') {
      return _convertFormalParameters(c);
    }
  }
  // No `formal_parameters` node → either `()` (no NAME tokens) or a bare
  // single `NAME` identifier. Any token that is not a paren is that name.
  final params = <jsast.FunctionParam>[];
  for (final c in node.children) {
    if (c is Token && c.value != '(' && c.value != ')') {
      params.add(
        jsast.IdentifierParam(jsast.Identifier(name: c.value)),
      );
    }
  }
  return params;
}

/// `concise_body = assignment_expression | LBRACE function_body RBRACE`.
///
/// In practice only the expression alternative is reachable today; the
/// `function_body` arm is kept so the bridge is already correct once the
/// grammar parses block bodies.
jsast.ArrowBody _convertConciseBody(ASTNode node) {
  final nodes = _nodeChildren(node);
  if (nodes.isNotEmpty) {
    final n = nodes.first;
    if (n.ruleName == 'function_body') {
      return jsast.BlockBody(_convertFunctionBody(n));
    }
    return jsast.ConciseBody(_convertExpression(n));
  }
  // Only brace tokens, no inner node → an empty block body `() => {}`.
  return const jsast.BlockBody(jsast.BlockStatement());
}

/*
 * Convert a `template_literal` node into a [jsast.TemplateLiteral].
 *
 * Handles both no-substitution templates (`` `abc` ``) and templates with
 * substitutions (`` `hello ${name}!` ``).
 *
 * In the grammar:
 * `template_literal = TEMPLATE_NO_SUB | TEMPLATE_HEAD { expression TEMPLATE_MIDDLE } expression TEMPLATE_TAIL ;`
 *
 * For a substitution template with N expressions, ESTree requires N + 1 quasis,
 * with `tail: false` for all except the final quasi (`tail: true`).
 */
jsast.TemplateLiteral _convertTemplateLiteral(ASTNode node) {
  // Case 1: no-substitution template literal: single TEMPLATE_NO_SUB token.
  if (node.children.length == 1) {
    final first = node.children.first;
    if (first is Token && first.type == 'TEMPLATE_NO_SUB') {
      final value = first.value;
      final inner = value.startsWith('`') && value.endsWith('`')
          ? value.substring(1, value.length - 1)
          : null;
      if (inner == null) _unsupported(node);

      final element = jsast.TemplateElement(
        cv: first.cv,
        raw: inner,
        cooked: inner,
        tail: true,
      );
      return jsast.TemplateLiteral(
        cv: first.cv,
        quasis: [element],
        expressions: const [],
      );
    }
    _unsupported(node);
  }

  // Case 2: substitution template literal.
  final children = node.children;
  var index = 0;

  // 1. Must start with a TEMPLATE_HEAD token.
  if (index >= children.length) _unsupported(node);
  final head = children[index++];
  if (head is! Token || head.type != 'TEMPLATE_HEAD') _unsupported(node);
  final headInner = head.value.startsWith('`') && head.value.endsWith(r'${')
      ? head.value.substring(1, head.value.length - 2)
      : null;
  if (headInner == null) _unsupported(node);

  final quasis = <jsast.TemplateElement>[
    jsast.TemplateElement(
      cv: head.cv,
      raw: headInner,
      cooked: headInner,
      tail: false,
    ),
  ];
  final expressions = <jsast.Expression>[];

  // 2. Loop through alternating (expression, delimiter) pairs.
  // Delimiter must be TEMPLATE_MIDDLE (continues loop) or TEMPLATE_TAIL (ends loop).
  while (true) {
    if (index >= children.length) _unsupported(node);
    final exprChild = children[index++];
    if (exprChild is! ASTNode) _unsupported(node);
    expressions.add(_convertExpression(exprChild));

    if (index >= children.length) _unsupported(node);
    final delim = children[index++];
    if (delim is! Token) _unsupported(node);

    if (delim.type == 'TEMPLATE_MIDDLE') {
      final middleInner =
          delim.value.startsWith('}') && delim.value.endsWith(r'${')
              ? delim.value.substring(1, delim.value.length - 2)
              : null;
      if (middleInner == null) _unsupported(node);
      quasis.add(jsast.TemplateElement(
        cv: delim.cv,
        raw: middleInner,
        cooked: middleInner,
        tail: false,
      ));
    } else if (delim.type == 'TEMPLATE_TAIL') {
      final tailInner = delim.value.startsWith('}') && delim.value.endsWith('`')
          ? delim.value.substring(1, delim.value.length - 1)
          : null;
      if (tailInner == null) _unsupported(node);
      quasis.add(jsast.TemplateElement(
        cv: delim.cv,
        raw: tailInner,
        cooked: tailInner,
        tail: true,
      ));
      break;
    } else {
      _unsupported(node);
    }
  }

  // Must have consumed all children.
  if (index < children.length) _unsupported(node);

  return jsast.TemplateLiteral(
    cv: head.cv,
    quasis: quasis,
    expressions: expressions,
  );
}

List<jsast.FunctionParam> _convertFormalParameters(ASTNode node) {
  // formal_parameters = formal_parameter { COMMA formal_parameter } [ COMMA ]
  // formal_parameter = ( NAME | binding_pattern ) [ EQUALS assignment_expression ]
  //                  | ELLIPSIS ( NAME | binding_pattern )
  return [
    for (final p in _nodeChildren(node)) _convertFormalParameter(p),
  ];
}

jsast.FunctionParam _convertFormalParameter(ASTNode node) {
  // formal_parameter = ( NAME | binding_pattern ) [ EQUALS assignment_expression ]
  //                  | ELLIPSIS ( NAME | binding_pattern )
  // Simple NAME identifiers and trailing rest parameters
  // (`...name`) are modelled; a destructuring target is declined.
  if (_hasToken(node, '...')) {
    // Rest parameter `...target`. A destructuring rest (`...[a,b]`, `...{x}`)
    // reuses the Phase-3 binding-pattern machinery — decline it rather than
    // mis-model. A simple `...name` bridges to a [jsast.RestParam].
    for (final c in node.children) {
      if (c is ASTNode && c.ruleName == 'binding_pattern') {
        _unsupported(c);
      }
    }
    // The gathered name is the sole non-`...` token in the node.
    String? name;
    for (final c in node.children) {
      if (c is Token && c.value != '...') {
        name = c.value;
        break;
      }
    }
    if (name == null) _internal(node, 'rest parameter: missing name');
    return jsast.RestParam(
      jsast.RestElement(argument: jsast.Identifier(name: name)),
    );
  }
  for (final c in node.children) {
    if (c is ASTNode && c.ruleName == 'binding_pattern') {
      _unsupported(c);
    }
  }
  // Default parameter `name = expr`. A destructuring target with
  // a default (`{x} = {}`, `[a] = []`) was already declined by the
  // `binding_pattern` guard above, so here the left is always a simple NAME.
  // The right is the sole child *node* — the `assignment_expression` the
  // grammar attaches after `=` — converted through the ordinary expression
  // path so the optimizer folds / renames / inlines it as the live code it is
  // (`function f(a = 1 + 2)` → `function f(a = 3)`).
  if (_hasToken(node, '=')) {
    String? name;
    for (final c in node.children) {
      if (c is Token && c.value != '=') {
        name = c.value;
        break;
      }
    }
    if (name == null) _internal(node, 'default parameter: missing name');
    ASTNode? rightNode;
    for (final c in node.children) {
      if (c is ASTNode) {
        rightNode = c;
        break;
      }
    }
    if (rightNode == null) {
      _internal(node, 'default parameter: missing default expression');
    }
    final right = _convertExpression(rightNode);
    return jsast.AssignmentParam(
      jsast.AssignmentPattern(
        left: jsast.Identifier(name: name),
        right: right,
      ),
    );
  }
  String? name;
  for (final c in node.children) {
    if (c is Token) {
      name = c.value;
      break;
    }
  }
  if (name == null) _internal(node, 'formal_parameter: missing name');
  return jsast.IdentifierParam(jsast.Identifier(name: name));
}

jsast.BlockStatement _convertFunctionBody(ASTNode node) {
  // function_body = { source_element }
  final stmts = <jsast.Statement>[];
  for (final n in _nodeChildren(node)) {
    // source_element children are statements or declarations.
    final item = _convertSourceElement(n);
    if (item is jsast.StatementItem) {
      stmts.add(item.statement);
    } else {
      stmts.add(
        jsast.DeclarationStatement((item as jsast.DeclarationItem).declaration),
      );
    }
  }
  return jsast.BlockStatement(body: stmts);
}

// =========================================================================
// Expressions — dispatch
// =========================================================================

jsast.Expression _convertExpression(ASTNode node) {
  switch (node.ruleName) {
    // Top-level expression rule: comma-separated sequence.
    case 'expression':
      return _convertExpressionRule(node);

    // Assignment
    case 'assignment_expression':
      return _convertAssignmentExpression(node);

    // Conditional and below
    case 'conditional_expression':
      return _convertConditionalExpression(node);

    // Short-circuit logical
    case 'nullish_coalescing_expression':
      return _convertLeftFoldLogical(node, '??');
    case 'logical_or_expression':
      return _convertLeftFoldLogical(node, '||');
    case 'logical_and_expression':
      return _convertLeftFoldLogical(node, '&&');

    // Bitwise
    case 'bitwise_or_expression':
      return _convertLeftFoldBinary(node, const ['|']);
    case 'bitwise_xor_expression':
      return _convertLeftFoldBinary(node, const ['^']);
    case 'bitwise_and_expression':
      return _convertLeftFoldBinary(node, const ['&']);

    // Equality / relational / shift / additive / multiplicative / exponentiation
    case 'equality_expression':
      return _convertLeftFoldBinary(
        node,
        const ['==', '!=', '===', '!=='],
      );
    case 'relational_expression':
      return _convertLeftFoldBinary(
        node,
        const ['<', '>', '<=', '>=', 'in', 'instanceof'],
      );
    case 'shift_expression':
      return _convertLeftFoldBinary(node, const ['<<', '>>', '>>>']);
    case 'additive_expression':
      return _convertLeftFoldBinary(node, const ['+', '-']);
    case 'multiplicative_expression':
      return _convertLeftFoldBinary(node, const ['*', '/', '%']);
    case 'exponentiation_expression':
      return _convertRightFoldBinary(node, '**');

    // Unary / postfix
    case 'unary_expression':
      return _convertUnaryExpression(node);
    case 'postfix_expression':
      return _convertPostfixExpression(node);

    // LHS / call / member / primary
    case 'left_hand_side_expression':
      return _convertLhsExpression(node);
    case 'call_expression':
      return _convertCallExpression(node);
    // optional_chain_expression is the main suffix-chain rule in the grammar —
    // it handles simple member_expression pass-through, dot access, bracket
    // access, AND function calls in addition to true optional-chain (?.); only
    // the ?. variants are Phase 2.
    case 'optional_chain_expression':
      return _convertOptionalChainExpression(node);
    case 'new_expression':
      return _convertNewExpression(node);
    case 'member_expression':
      return _convertMemberExpression(node);
    case 'primary_expression':
      return _convertPrimaryExpression(node);

    // `import.meta` — the module meta-property. The grammar emits a dedicated
    // `import_meta` leaf whose children are the three bare tokens
    // `[Token("import"), Token("."), Token("meta")]` (no Node child). It lowers
    // to the atomic [jsast.ImportMeta] leaf, the sibling of `new.target`: the
    // `.meta` is part of the fixed spelling, not a member access, so nothing
    // is walked.
    case 'import_meta':
      return _convertImportMeta(node);

    // `import(x)` — the dynamic-import call expression. The grammar emits a
    // dedicated `dynamic_import` node whose children are
    // `[Token("import"), Token("("), Node(source_expr), Token(")")]` — a single
    // operand (the module-specifier expression) wrapped in the `import( … )`
    // spelling. It lowers to the compound [jsast.ImportExpression] node: unlike
    // `import.meta` (an atomic leaf), this one recurses into its `source`
    // child, so a fold inside the specifier (e.g. `import("a" + "b")` →
    // `import("ab")`) propagates.
    case 'dynamic_import':
      return _convertDynamicImport(node);

    // Literals
    case 'array_literal':
      return _convertArrayLiteral(node);
    case 'object_literal':
      return _convertObjectLiteral(node);

    // A plain, generator, or async function in value position —
    // an IIFE `(function(){})()`, an assigned function
    // `x = function(){}`, a named recursive `function f(){…f()…}`, a
    // callback `arr.map(function(x){return x})`, `async function(){}`, etc.
    case 'function_expression':
    case 'generator_expression':
    case 'async_function_expression':
    case 'async_generator_expression':
      return _convertFunctionExpression(node);

    // An `await` expression inside an async function body.
    case 'await_expression':
      return _convertAwaitExpression(node);

    // A `yield` / `yield* x` expression inside a generator body.
    case 'yield_expression':
      return _convertYieldExpression(node);

    // Concise-body arrow function. `_convertArrowFunction`
    // itself declines the ambiguous `() => {}` / object-body case and
    // (until the grammar parses them) never sees a block body.
    case 'arrow_function':
      return _convertArrowFunction(node, false);

    // Async arrow function. The grammar rule
    // `async_arrow_function = "async" arrow_parameters ARROW concise_body`
    // is the plain `arrow_function` shape plus a leading `async` literal, so
    // `_convertArrowFunction` handles its children unchanged (the `async`
    // token is not a node) — we just set `isAsync`.
    case 'async_arrow_function':
      return _convertArrowFunction(node, true);

    // Template literal, with or without substitutions.
    case 'template_literal':
      return _convertTemplateLiteral(node);

    // Class expression. `_convertClassExpression` itself declines the
    // sub-forms the grammar admits but the typed slice does not yet model
    // via unsupported-syntax, so an unrepresentable member still drops the
    // whole file to WHITESPACE_ONLY rather than mis-emitting.
    case 'class_expression':
      return _convertClassExpression(node);

    // The remaining function-valued and ES2015+ expression forms the
    // typed bridge does not yet represent. DECLINE GRACEFULLY
    // (unsupported-syntax → the CLI falls back to WHITESPACE_ONLY and
    // still emits valid JS).
    case 'tagged_template_expression':
    case 'new_target_expression':
      _unsupported(node);

    default:
      _internal(node, "unknown expression rule '${node.ruleName}'");
  }
}

// -------------------------------------------------------------------------
// expression rule (comma-sequence)
// -------------------------------------------------------------------------

jsast.Expression _convertExpressionRule(ASTNode node) {
  // expression = assignment_expression { COMMA assignment_expression }
  final nodes = _nodeChildren(node);
  if (nodes.length == 1) {
    return _convertExpression(nodes[0]);
  } else if (nodes.isEmpty) {
    _internal(node, 'expression: no children');
  } else {
    // `a, b, c` — the comma operator. The `COMMA` tokens
    // are already dropped by `_nodeChildren`, so `nodes` is exactly the
    // `assignment_expression` operand list in source order. Convert each
    // into a `SequenceExpression` operand. (A single failed operand
    // propagates its error, dropping the whole file to WHITESPACE_ONLY.)
    return jsast.SequenceExpression(
      expressions: [for (final n in nodes) _convertExpression(n)],
    );
  }
}

// -------------------------------------------------------------------------
// assignment_expression
// -------------------------------------------------------------------------

jsast.Expression _convertAssignmentExpression(ASTNode node) {
  // assignment_expression = conditional_expression
  //                       | left_hand_side_expression assignment_operator assignment_expression
  final nodes = _nodeChildren(node);
  if (nodes.length == 1) {
    // Pass-through to conditional_expression.
    return _convertExpression(nodes[0]);
  }
  if (nodes.length == 3) {
    // nodes[0] = lhs, nodes[1] = assignment_operator, nodes[2] = rhs
    final lhs = _convertExpression(nodes[0]);
    final opVals = _tokenVals(nodes[1]);
    final opStr = opVals.isEmpty ? '=' : opVals.first;
    final op = _parseAssignmentOp(opStr);
    if (op == null) _internal(node, "unknown assignment operator '$opStr'");
    final rhs = _convertExpression(nodes[2]);
    final target = _exprToAssignmentTarget(lhs, node);
    return jsast.AssignmentExpression(
      operator: op,
      left: target,
      right: rhs,
    );
  }
  _internal(
    node,
    'assignment_expression: unexpected ${nodes.length} node children',
  );
}

jsast.AssignmentTarget _exprToAssignmentTarget(
  jsast.Expression expr,
  ASTNode ctx,
) {
  if (expr is jsast.Identifier) {
    return jsast.IdentifierTarget(expr);
  }
  if (expr is jsast.MemberExpression) {
    return jsast.MemberTarget(expr);
  }
  throw BridgeError.unsupportedSyntax(
    'DestructuringAssignmentTarget',
    _loc(ctx),
  );
}

jsast.AssignmentOperator? _parseAssignmentOp(String s) {
  switch (s) {
    case '=':
      return jsast.AssignmentOperator.eq;
    case '+=':
      return jsast.AssignmentOperator.addEq;
    case '-=':
      return jsast.AssignmentOperator.subEq;
    case '*=':
      return jsast.AssignmentOperator.mulEq;
    case '/=':
      return jsast.AssignmentOperator.divEq;
    case '%=':
      return jsast.AssignmentOperator.modEq;
    case '**=':
      return jsast.AssignmentOperator.expEq;
    case '<<=':
      return jsast.AssignmentOperator.leftShiftEq;
    case '>>=':
      return jsast.AssignmentOperator.rightShiftEq;
    case '>>>=':
      return jsast.AssignmentOperator.unsignedRightShiftEq;
    case '|=':
      return jsast.AssignmentOperator.bitOrEq;
    case '^=':
      return jsast.AssignmentOperator.bitXorEq;
    case '&=':
      return jsast.AssignmentOperator.bitAndEq;
    // ES2021 logical assignment operators.
    case '&&=':
      return jsast.AssignmentOperator.logicalAndEq;
    case '||=':
      return jsast.AssignmentOperator.logicalOrEq;
    case '??=':
      return jsast.AssignmentOperator.nullishCoalescingEq;
    default:
      return null;
  }
}

// -------------------------------------------------------------------------
// conditional_expression
// -------------------------------------------------------------------------

jsast.Expression _convertConditionalExpression(ASTNode node) {
  // conditional_expression = nullish_coalescing_expression
  //                        | nullish_coalescing_expression "?" assignment_expression ":" assignment_expression
  final nodes = _nodeChildren(node);
  if (nodes.length == 1) {
    return _convertExpression(nodes[0]);
  }
  if (nodes.length == 3) {
    // test ? consequent : alternate
    final test = _convertExpression(nodes[0]);
    final consequent = _convertExpression(nodes[1]);
    final alternate = _convertExpression(nodes[2]);
    return jsast.ConditionalExpression(
      test: test,
      consequent: consequent,
      alternate: alternate,
    );
  }
  _internal(node, 'conditional_expression: ${nodes.length} node children');
}

// -------------------------------------------------------------------------
// Left-fold binary: A { op A } → BinaryExpression / LogicalExpression
// -------------------------------------------------------------------------

/// Left-fold for logical operators (&&, ||, ??)
jsast.Expression _convertLeftFoldLogical(ASTNode node, String opTok) {
  final nodes = _nodeChildren(node);
  if (nodes.length == 1) {
    return _convertExpression(nodes[0]);
  }
  // Multiple children: fold left. Children interleave Node, Token(op), Node...
  var left = _convertExpression(nodes[0]);
  final op = _parseLogicalOp(opTok);
  if (op == null) _internal(node, "unknown logical op '$opTok'");
  for (final rightN in nodes.skip(1)) {
    final right = _convertExpression(rightN);
    left = jsast.LogicalExpression(operator: op, left: left, right: right);
  }
  return left;
}

jsast.LogicalOperator? _parseLogicalOp(String s) {
  switch (s) {
    case '&&':
      return jsast.LogicalOperator.and;
    case '||':
      return jsast.LogicalOperator.or;
    case '??':
      return jsast.LogicalOperator.nullishCoalescing;
    default:
      return null;
  }
}

/// Left-fold for binary operators (A { op A } form).
/// `allowedOps` lists the expected operator tokens for this rule.
jsast.Expression _convertLeftFoldBinary(ASTNode node, List<String> allowedOps) {
  final nodes = _nodeChildren(node);
  if (nodes.length == 1) {
    return _convertExpression(nodes[0]);
  }
  // Walk the flat children list: Node, Token(op), Node, Token(op), Node...
  // We reconstruct the operator-node pairs from the interleaved children.
  var leftExpr = _convertExpression(nodes[0]);
  final ops = <String>[];
  for (final c in node.children) {
    if (c is Token && allowedOps.contains(c.value)) {
      ops.add(c.value);
    }
  }
  var opIndex = 0;
  for (final rightN in nodes.skip(1)) {
    if (opIndex >= ops.length) {
      _internal(node, 'convert_left_fold_binary: operator count < node count');
    }
    final opStr = ops[opIndex++];
    final op = _parseBinaryOp(opStr);
    if (op == null) _internal(node, "unknown binary op '$opStr'");
    final right = _convertExpression(rightN);
    leftExpr = jsast.BinaryExpression(
      operator: op,
      left: leftExpr,
      right: right,
    );
  }
  return leftExpr;
}

/// Right-fold for exponentiation: A ** A is right-associative.
jsast.Expression _convertRightFoldBinary(ASTNode node, String opStr) {
  final nodes = _nodeChildren(node);
  if (nodes.length == 1) {
    return _convertExpression(nodes[0]);
  }
  if (nodes.length == 2) {
    final op = _parseBinaryOp(opStr);
    if (op == null) _internal(node, "unknown binary op '$opStr'");
    final left = _convertExpression(nodes[0]);
    final right = _convertExpression(nodes[1]);
    return jsast.BinaryExpression(operator: op, left: left, right: right);
  }
  _internal(node, 'exponentiation_expression: ${nodes.length} nodes');
}

jsast.BinaryOperator? _parseBinaryOp(String s) {
  switch (s) {
    case '==':
      return jsast.BinaryOperator.eq;
    case '!=':
      return jsast.BinaryOperator.notEq;
    case '===':
      return jsast.BinaryOperator.strictEq;
    case '!==':
      return jsast.BinaryOperator.strictNotEq;
    case '<':
      return jsast.BinaryOperator.lt;
    case '<=':
      return jsast.BinaryOperator.ltEq;
    case '>':
      return jsast.BinaryOperator.gt;
    case '>=':
      return jsast.BinaryOperator.gtEq;
    case '<<':
      return jsast.BinaryOperator.leftShift;
    case '>>':
      return jsast.BinaryOperator.rightShift;
    case '>>>':
      return jsast.BinaryOperator.unsignedRightShift;
    case '+':
      return jsast.BinaryOperator.add;
    case '-':
      return jsast.BinaryOperator.sub;
    case '*':
      return jsast.BinaryOperator.mul;
    case '/':
      return jsast.BinaryOperator.div;
    case '%':
      return jsast.BinaryOperator.mod;
    case '**':
      return jsast.BinaryOperator.exp;
    case '|':
      return jsast.BinaryOperator.bitOr;
    case '^':
      return jsast.BinaryOperator.bitXor;
    case '&':
      return jsast.BinaryOperator.bitAnd;
    case 'in':
      return jsast.BinaryOperator.inOp;
    case 'instanceof':
      return jsast.BinaryOperator.instanceOf;
    default:
      return null;
  }
}

// -------------------------------------------------------------------------
// unary_expression
// -------------------------------------------------------------------------

jsast.Expression _convertUnaryExpression(ASTNode node) {
  // unary_expression = postfix_expression
  //                  | "delete" | "void" | "typeof" | PLUS | MINUS | TILDE | BANG
  //                    unary_expression
  //
  // BUG HISTORY — *why this is not a simple child-count switch.* The
  // prefix operator (`!`, `-`, `typeof`, …) is a **token** child, and the
  // operand is an **AST-node** child. `_nodeChildren` deliberately drops
  // token children (it returns only `ASTNode`s), so BOTH
  // grammar alternatives expose *exactly one* AST child node:
  //
  //     postfix_expression           → children = [ Node(operand) ]
  //     "!" unary_expression         → children = [ Token("!"), Node(operand) ]
  //                                                              ^^^^^^^^^^^^^
  //                                     _nodeChildren() = [ Node(operand) ]  (len 1)
  //
  // A naive `if (_nodeChildren(node).length == 1) { pass-through }`
  // would therefore mis-classify *every* prefix-operator form as a
  // pass-through and silently return the bare operand — `!a` emitted as
  // `a`, `-b` as `b`, `~c` as `c`, `typeof x` as `x`. That is a
  // **miscompile**, not a missed optimization.
  //
  // The correct discriminator is the *presence of a recognized prefix
  // operator token*, independent of how many AST child nodes there are.
  jsast.UnaryOperator? op;
  for (final c in node.children) {
    if (c is Token) {
      op = _unaryOperatorFromStr(c.value);
      if (op != null) break;
    }
  }
  final nodes = _nodeChildren(node);
  if (nodes.isEmpty) _internal(node, 'unary_expression: missing argument');
  final argN = nodes.first;
  final foundOp = op;
  if (foundOp == null) {
    // No RECOGNIZED *pure-unary* prefix operator. Either this is the genuine
    // `postfix_expression` pass-through alternative (just the operand), OR a
    // prefix `++`/`--` (an [jsast.UpdateExpression], a *separate* node from
    // `UnaryExpression` because `++`/`--` mutate their operand). The two are
    // distinguished by the presence of a `++`/`--` token: a bare operand
    // passes through; a prefix update becomes `UpdateExpression { prefix:
    // true }` over the converted operand.
    final updateOp = _updateOperatorFromNode(node);
    if (updateOp != null) {
      return jsast.UpdateExpression(
        operator: updateOp,
        prefix: true,
        argument: _convertExpression(argN),
      );
    }
    return _convertExpression(argN);
  }
  return jsast.UnaryExpression(
    operator: foundOp,
    prefix: true,
    argument: _convertExpression(argN),
  );
}

/// Map a prefix-operator token's text to its [jsast.UnaryOperator]. Returns
/// null for any token that is not a unary prefix operator (the operand
/// of a `postfix_expression` pass-through, for instance), which lets the
/// caller use "did we find an operator?" as the alternative-discriminator.
jsast.UnaryOperator? _unaryOperatorFromStr(String s) {
  switch (s) {
    case '-':
      return jsast.UnaryOperator.negate;
    case '+':
      return jsast.UnaryOperator.plus;
    case '!':
      return jsast.UnaryOperator.not;
    case '~':
      return jsast.UnaryOperator.bitNot;
    case 'typeof':
      return jsast.UnaryOperator.typeOf;
    case 'void':
      return jsast.UnaryOperator.voidOp;
    case 'delete':
      return jsast.UnaryOperator.deleteOp;
    default:
      return null;
  }
}

// -------------------------------------------------------------------------
// postfix_expression
// -------------------------------------------------------------------------

jsast.Expression _convertPostfixExpression(ASTNode node) {
  // postfix_expression = left_hand_side_expression [ PLUS_PLUS | MINUS_MINUS ]
  //
  // The optional `++`/`--` is a *token* child (dropped by `_nodeChildren`),
  // so both alternatives expose exactly one AST child: the operand. A present
  // `++`/`--` token becomes `UpdateExpression { prefix: false }` over that
  // operand; its absence is the plain pass-through.
  final nodes = _nodeChildren(node);
  if (nodes.length != 1) {
    _internal(node, 'postfix_expression: unexpected shape');
  }
  final operand = nodes.first;
  final updateOp = _updateOperatorFromNode(node);
  if (updateOp != null) {
    return jsast.UpdateExpression(
      operator: updateOp,
      prefix: false,
      argument: _convertExpression(operand),
    );
  }
  return _convertExpression(operand);
}

/// If `node` carries a `++` or `--` token child, return the matching
/// [jsast.UpdateOperator]; otherwise null. Used to distinguish an
/// [jsast.UpdateExpression] from a plain pass-through in both the prefix
/// (`unary_expression`) and postfix (`postfix_expression`) grammar forms.
jsast.UpdateOperator? _updateOperatorFromNode(ASTNode node) {
  if (_hasToken(node, '++')) {
    return jsast.UpdateOperator.increment;
  } else if (_hasToken(node, '--')) {
    return jsast.UpdateOperator.decrement;
  }
  return null;
}

// -------------------------------------------------------------------------
// left_hand_side_expression
// -------------------------------------------------------------------------

jsast.Expression _convertLhsExpression(ASTNode node) {
  // left_hand_side_expression = call_expression | optional_chain_expression | member_expression
  final child = _soleNode(node);
  if (child == null) _internal(node, 'lhs_expression: expected 1 child');
  return _convertExpression(child);
}

// -------------------------------------------------------------------------
// optional_chain_expression
// -------------------------------------------------------------------------

/*
 * Convert `optional_chain_expression` — the grammar rule that wraps ALL
 * suffix operations on a `member_expression` base:
 *
 * ```text
 * optional_chain_expression = member_expression
 *   { OPTIONAL_CHAIN NAME | OPTIONAL_CHAIN ... | DOT NAME | LBRACKET expr RBRACKET | arguments | template_literal }
 * ```
 *
 * Handles: simple pass-through (no suffix), dot-access, bracket-access, and
 * function-call suffixes, plus the OPTIONAL_CHAIN (`?.`) forms `a?.b` /
 * `a?.[k]` / `a?.()` — each optional link becomes an
 * [jsast.OptionalMemberExpression] / [jsast.OptionalCallExpression], and a
 * chain containing any optional link is wrapped once in a
 * [jsast.ChainExpression].
 */
jsast.Expression _convertOptionalChainExpression(ASTNode node) {
  final nodes = _nodeChildren(node);
  if (nodes.isEmpty) {
    _internal(node, 'optional_chain_expression: no children');
  }

  // Base: the first node child is always the member_expression.
  var base = _convertExpression(nodes[0]);

  // Whether any `?.` link appeared in this chain. If so, the whole spine is
  // wrapped once in a `ChainExpression` (the boundary at which the `undefined`
  // short-circuit resolves) before we return.
  var sawOptional = false;

  // Walk any additional suffix operations in the children after the base.
  // Children layout after the base member_expression:
  //   DOT NAME → dot access
  //   LBRACKET Node(expression) RBRACKET → computed access
  //   Node(arguments) → function call
  //   Node(template_literal) → tagged template (Phase 2)
  //
  // We iterate the raw children list to find the suffixes.
  var i = 0;
  final children = node.children;
  // Skip past the first Node (the base member_expression).
  while (i < children.length) {
    if (children[i] is ASTNode) {
      i += 1;
      break;
    }
    i += 1;
  }

  // Now process remaining children as suffix groups.
  while (i < children.length) {
    final child = children[i];
    if (child is Token && child.value == '?.') {
      // OPTIONAL_CHAIN — the *following* suffix is optional. The parse
      // tree spells `?.` as its own token followed directly by the
      // suffix (confirmed by parse-tree dump):
      //   `a?.b`    → ?.  NAME            → OptionalMember (dot)
      //   `a?.[k]`  → ?.  [ expr ]        → OptionalMember (computed)
      //   `a?.()`   → ?.  Node(arguments) → OptionalCall
      // A non-optional suffix that follows (e.g. the `.c` in `a?.b.c`)
      // is handled by the ordinary arms below, so only the `?.`-marked
      // link becomes an `Optional*` node.
      sawOptional = true;
      i += 1;
      final next = i < children.length ? children[i] : null;
      if (next is Token && next.value == '[') {
        // `?.[` expr `]` — optional computed access.
        i += 1;
        while (i < children.length) {
          final keyChild = children[i];
          if (keyChild is ASTNode) {
            final key = _convertExpression(keyChild);
            base = jsast.OptionalMemberExpression(
              object: base,
              property: key,
              computed: true,
            );
            i += 1;
            break;
          }
          i += 1;
        }
        // Skip the RBRACKET.
        if (i < children.length) {
          final rb = children[i];
          if (rb is Token && rb.value == ']') {
            i += 1;
          }
        }
      } else if (next is ASTNode && next.ruleName == 'arguments') {
        // `?.(` args `)` — optional call.
        final args = _convertArguments(next);
        base = jsast.OptionalCallExpression(callee: base, arguments: args);
        i += 1;
      } else if (_extractIdentName(next) != null) {
        // `?.` NAME / identifier_name — optional dot access (the bare name
        // token or identifier_name node sits directly after `?.`, with no
        // interposed `.`).
        final propName = _extractIdentName(next)!;
        i += 1;
        base = jsast.OptionalMemberExpression(
          object: base,
          property: jsast.Identifier(name: propName),
          computed: false,
        );
      } else {
        _internal(
          node,
          'optional_chain_expression: unexpected child after `?.`',
        );
      }
    } else if (child is Token && child.value == '.') {
      // DOT NAME / identifier_name — dot property access.
      i += 1;
      final propName = _extractIdentName(
        i < children.length ? children[i] : null,
      );
      if (propName == null) {
        _internal(
          node,
          'optional_chain_expression: missing property name after .',
        );
      }
      i += 1;
      base = jsast.MemberExpression(
        object: base,
        property: jsast.Identifier(name: propName),
        computed: false,
      );
    } else if (child is Token && child.value == '[') {
      // LBRACKET expression RBRACKET — computed access.
      i += 1;
      // Find the Node child (the key expression).
      while (i < children.length) {
        final keyChild = children[i];
        if (keyChild is ASTNode) {
          final key = _convertExpression(keyChild);
          base = jsast.MemberExpression(
            object: base,
            property: key,
            computed: true,
          );
          i += 1;
          break;
        }
        i += 1;
      }
      // Skip the RBRACKET.
      if (i < children.length) {
        final rb = children[i];
        if (rb is Token && rb.value == ']') {
          i += 1;
        }
      }
    } else if (child is ASTNode && child.ruleName == 'arguments') {
      // Function call via arguments node.
      final args = _convertArguments(child);
      base = jsast.CallExpression(callee: base, arguments: args);
      i += 1;
    } else if (child is ASTNode &&
        (child.ruleName == 'template_literal' ||
            child.ruleName == 'argument_list')) {
      // Tagged template → Phase 2.
      throw BridgeError.unsupportedSyntax(child.ruleName, _loc(child));
    } else {
      i += 1; // Skip unknown tokens (e.g. closing brackets already consumed).
    }
  }

  // If any `?.` link appeared, wrap the whole spine once in a
  // `ChainExpression` — the ESTree boundary marker at which the `undefined`
  // short-circuit resolves. A chain with no optional link (a plain
  // `a.b.c` / `f()`) is returned bare, exactly as before.
  if (sawOptional) {
    base = jsast.ChainExpression(expression: base);
  }

  return base;
}

// -------------------------------------------------------------------------
// new_expression
// -------------------------------------------------------------------------

jsast.Expression _convertNewExpression(ASTNode node) {
  // new_expression = member_expression | "new" new_expression
  // Simple member_expression pass-through (no "new" keyword).
  if (!_hasToken(node, 'new')) {
    final child = _soleNode(node);
    if (child == null) _internal(node, 'new_expression: expected 1 child');
    return _convertExpression(child);
  }
  // `"new" new_expression` — the BARE `new X` form (no argument parens). It is
  // semantically identical to `new X()`, so we build a `NewExpression` with an
  // EMPTY argument list; the emitter prints the canonical `new X()`. (The
  // *argumented* `new X(args)` form is parsed as a `member_expression`, not a
  // `new_expression`, and is converted in `_convertMemberExpression`.)
  final calleeNode = _soleNode(node);
  if (calleeNode == null) {
    _internal(node, 'new_expression: expected callee after `new`');
  }
  final callee = _convertExpression(calleeNode);
  return jsast.NewExpression(callee: callee, arguments: const []);
}

// -------------------------------------------------------------------------
// call_expression
// -------------------------------------------------------------------------

jsast.Expression _convertCallExpression(ASTNode node) {
  // call_expression = member_expression arguments
  //                 | call_expression arguments
  //                 | call_expression LBRACKET expression RBRACKET
  //                 | call_expression DOT NAME
  //                 | call_expression OPTIONAL_CHAINING ...
  //
  // The grammar parser handles left-recursion by breaking on the
  // first alternative. For simple calls `f(x)`:
  //   children: [Node("member_expression"), Node("arguments")]
  // For chained calls `f(x)(y)` the parser's left-recursion guard
  // means it will only capture the innermost call at this version.
  // More complex patterns are handled below by walking the child types.

  final nodes = _nodeChildren(node);
  if (nodes.isEmpty) _internal(node, 'call_expression: no children');

  // Optional chaining (`a?.b`, `f?.()`) is Phase 2. Decline so the CLI
  // falls back to WHITESPACE_ONLY rather than risk dropping the `?.`.
  if (_hasToken(node, '?.')) _unsupported(node);

  // A `call_expression` node is a FLAT suffix chain: a base
  // (`member_expression` / `primary_expression`) followed by any number of
  // suffixes, in source order:
  //   - `arguments`   → a call            `base(args)`
  //   - `. NAME`      → dot member        `base.name`
  //   - `[ expr ]`    → computed member   `base[expr]`
  //
  // For example the parser yields, for
  //   `f().x`  : [member_expression(f), arguments(()), Token("."), Token("x")]
  //   `f()[k]` : [member_expression(f), arguments(()), "[", expression(k), "]"]
  //   `f()()`  : [member_expression(f), arguments(()), arguments(())]
  //
  // We fold EVERY suffix left-to-right onto the growing `base`,
  // mirroring `_convertMemberExpression`'s member walk with the
  // `arguments` (call) case added. This also subsumes the chained-call
  // `f()()` fold. Any token we don't recognise here is rejected
  // (fail-closed: an error feeds the WHITESPACE_ONLY fallback, never a
  // wrong program).
  final children = node.children;
  if (children.isEmpty || children.first is! ASTNode) {
    _internal(node, 'call_expression: expected a base expression');
  }
  var base = _convertExpression(children.first as ASTNode);

  var i = 1;
  while (i < children.length) {
    final child = children[i];
    if (child is ASTNode && child.ruleName == 'arguments') {
      // `(args)` — a call applied to the current base.
      final args = _convertArguments(child);
      base = jsast.CallExpression(callee: base, arguments: args);
      i += 1;
    } else if (child is Token && child.value == '.') {
      // `.NAME` / `.identifier_name` — dot (non-computed) member access.
      final propName = _extractIdentName(
        i + 1 < children.length ? children[i + 1] : null,
      );
      if (propName == null) {
        _internal(node, 'call_expression.dot: missing property name');
      }
      base = jsast.MemberExpression(
        object: base,
        property: jsast.Identifier(name: propName),
        computed: false,
      );
      i += 2; // consume DOT + NAME (or identifier_name)
    } else if (child is Token && child.value == '[') {
      // `[expr]` — computed member access.
      // The key is the next Node child; skip to it.
      ASTNode? keyNode;
      for (var j = i + 1; j < children.length; j++) {
        if (children[j] is ASTNode) {
          keyNode = children[j] as ASTNode;
          break;
        }
      }
      if (keyNode == null) {
        _internal(node, 'call_expression.computed: missing key');
      }
      final key = _convertExpression(keyNode);
      base = jsast.MemberExpression(
        object: base,
        property: key,
        computed: true,
      );
      // Advance past `[ … ]` to the matching RBRACKET.
      i += 1;
      while (i < children.length) {
        final c = children[i];
        final isRbracket = c is Token && c.value == ']';
        i += 1;
        if (isRbracket) break;
      }
    } else {
      // Anything else (tagged template, `new`/`super`, a stray token) is
      // not yet representable — fail closed rather than drop it.
      _unsupported(node);
    }
  }

  return base;
}

List<jsast.Expression> _convertArguments(ASTNode node) {
  // arguments = LPAREN [ argument_list [ COMMA ] ] RPAREN
  // argument_list = argument { COMMA argument }
  // argument = [ ELLIPSIS ] assignment_expression
  final nodes = _nodeChildren(node);
  final args = <jsast.Expression>[];
  for (final n in nodes) {
    if (n.ruleName == 'argument_list') {
      for (final argN in _nodeChildren(n)) {
        args.add(_convertArgument(argN));
      }
    } else if (n.ruleName.contains('expression') ||
        n.ruleName == 'assignment_expression') {
      args.add(_convertExpression(n));
    }
  }
  return args;
}

jsast.Expression _convertArgument(ASTNode node) {
  // argument = [ ELLIPSIS ] assignment_expression
  //
  // A spread argument `f(...a)` parses to a `spread_element` node whose
  // children are `[ Token("..."), Node(assignment_expression) ]` — the
  // ELLIPSIS token sits directly under `spread_element` (confirmed by dumping
  // the parse tree), so `_hasToken(node, "...")` fires on exactly this shape.
  // Convert the inner expression and wrap it as `SpreadElement`.
  // `_nodeChildren` strips the ELLIPSIS token, leaving the single
  // assignment_expression Node.
  if (_hasToken(node, '...')) {
    final nodes = _nodeChildren(node);
    if (nodes.isEmpty) {
      _internal(node, 'spread argument: missing expression');
    }
    return jsast.SpreadElement(argument: _convertExpression(nodes.first));
  }
  // The parser collapses the single-alternative `argument` production, so the
  // node we receive here IS the `assignment_expression` itself. For an
  // assignment argument like `f(x = 1)` that node's children are
  //   [left_hand_side_expression(x), assignment_operator(=), assignment_expression(1)]
  // Unwrapping to the FIRST child would grab only the LHS `x` and silently
  // drop `= 1`, miscompiling `f(x=1)` into `f(x)` (and `f(x+=1)` into `f(x)`,
  // `f(x=y=1)` into `f(x)`, …). We must convert the WHOLE node, so the
  // assignment is preserved by `_convertAssignmentExpression`.
  //
  // If a future grammar revision reintroduces an explicit `argument` wrapper
  // node (rather than the collapsed assignment_expression), unwrap it to its
  // sole child first; otherwise convert the node directly.
  if (node.ruleName == 'argument') {
    final nodes = _nodeChildren(node);
    if (nodes.isEmpty) _internal(node, 'argument: missing expression');
    return _convertExpression(nodes.first);
  }
  return _convertExpression(node);
}

// -------------------------------------------------------------------------
// import.meta
// -------------------------------------------------------------------------

/// `import.meta` — the module meta-property. The grammar emits a dedicated
/// `import_meta` leaf whose children are the three bare tokens
/// `[Token("import"), Token("."), Token("meta")]` (no Node child), so — exactly
/// like `new.target` — there is no object / property to fold; the whole thing
/// is one atomic primary. It lowers to the [jsast.ImportMeta] leaf: the
/// `.meta` is part of the fixed spelling, NOT a member access. We take the
/// `import` token's `cv` as the node's provenance (the meta-property is a single
/// conceptual read).
jsast.Expression _convertImportMeta(ASTNode node) {
  final first = node.children.isEmpty ? null : node.children.first;
  final cv = first is Token ? first.cv : null;
  return jsast.ImportMeta(cv: cv);
}

// -------------------------------------------------------------------------
// import(x) — dynamic import
// -------------------------------------------------------------------------

/// `import(x)` — the dynamic-`import()` call expression. The grammar emits a
/// dedicated `dynamic_import` node with children
/// `[Token("import"), Token("("), Node(source_expr), Token(")")]`: exactly one
/// Node child — the module-specifier expression — flanked by the fixed
/// `import( … )` spelling tokens. We convert that sole child via
/// [_convertExpression] and wrap it in the compound
/// [jsast.ImportExpression].
///
/// Unlike `import.meta` (an atomic *leaf* with no operand), this node has a
/// real `source` operand the downstream passes walk into, so a fold inside the
/// specifier propagates — e.g. `import("a" + "b")` collapses to `import("ab")`.
/// We take the `import` token's `cv` as the node's provenance (the dynamic
/// import is one conceptual construct, mirroring [_convertImportMeta]).
///
/// `_nodeChildren` skips the three bare tokens, so the specifier is
/// `_nodeChildren(node).first`. If it is somehow absent (a malformed tree),
/// we surface an internal error rather than silently dropping the operand.
jsast.Expression _convertDynamicImport(ASTNode node) {
  final first = node.children.isEmpty ? null : node.children.first;
  final cv = first is Token ? first.cv : null;
  final nodes = _nodeChildren(node);
  if (nodes.isEmpty) {
    _internal(node, 'dynamic_import: no source expression');
  }
  final source = _convertExpression(nodes.first);
  return jsast.ImportExpression(cv: cv, source: source);
}

// -------------------------------------------------------------------------
// member_expression
// -------------------------------------------------------------------------

jsast.Expression _convertMemberExpression(ASTNode node) {
  // member_expression = primary_expression
  //                   | member_expression LBRACKET expression RBRACKET  (computed)
  //                   | member_expression DOT NAME                       (property)
  //                   | member_expression OPTIONAL_CHAINING ...          (unsupported)
  //                   | "new" member_expression arguments                (unsupported Phase 2)
  //                   | "super" ...                                      (unsupported)
  //
  // The grammar parser resolves left-recursion by returning the first match,
  // so for `a.b` children could be [Node(primary), Token("."), Token("b")]
  // and for `a[k]` they could be [Node(primary), Token("["), Node(expression), Token("]")].

  final nodes = _nodeChildren(node);

  // Every member_expression has at least one Node child (the primary base) —
  // EXCEPT two reserved-word forms whose base is a bare *token*, not a Node:
  //   * the `super`-based forms (`super.x`, `super.m(…)`)
  //   * the `new.target` meta-property (`[new, ., target]` tokens)
  // Both are handled below, so only reject a genuinely empty node here.
  final firstChild = node.children.isEmpty ? null : node.children.first;
  final superBase = firstChild is Token && firstChild.value == 'super';
  // `new.target` is the meta-property: three bare tokens `new . target` and
  // NO Node child. (`new X(args)` — the argumented constructor — always has a
  // Node child, its callee, so it stays in the base-init path below; and a
  // lone `new` without a callee never parses.) Distinguishing on
  // `nodes.isEmpty` keeps the two `new` forms cleanly apart.
  final newTarget =
      nodes.isEmpty && _hasToken(node, 'new') && _hasToken(node, 'target');
  if (nodes.isEmpty && !superBase && !newTarget) {
    _internal(node, 'member_expression: no children');
  }

  // Optional chain — Phase 2.
  if (_hasToken(node, '?.')) {
    throw BridgeError.unsupportedSyntax('OptionalMemberExpression', _loc(node));
  }

  // `new.target` — the meta-property. The grammar emits it as three bare
  // tokens `[Token("new"), Token("."), Token("target")]` with no Node child,
  // so `newTarget` (computed above) is true exactly here. It lowers to the
  // atomic `NewTarget` leaf: the `.` is part of the fixed spelling, NOT a
  // member access, so there is no object / property to fold — the whole thing
  // is one primary. We take the `new` token's `cv` as the node's provenance
  // (the meta-property is a single conceptual read). (The argumented
  // `new X(args)` constructor form has a Node callee and is handled by the
  // base-init below; the two never collide because that form is not
  // `nodes.isEmpty`.)
  if (newTarget) {
    final cv = firstChild is Token ? firstChild.cv : null;
    return jsast.NewTarget(cv: cv);
  }

  // `super`. Unlike every other primary, `super` is a reserved word that the
  // grammar emits as a *bare token* directly among the member_expression
  // children (not wrapped in a `primary_expression` Node), so
  // `super.m`/`super[k]`/`super(a)` arrive as `[Token("super"), <suffix…>]`.
  // It is handled in two places: a lone `super` (degenerate, no suffix) is
  // returned here; a `super` with a suffix chain becomes the `base` in the
  // suffix-fold below. `super` is syntactically legal only inside a method /
  // derived constructor, but that is enforced upstream — the bridge simply
  // lowers whatever the parser produced.

  // A bare primary has a SINGLE child overall (just the
  // primary_expression Node, no suffix tokens). We check the full
  // children list, NOT just the Node children: `a.b` has one Node
  // child (`a`) but two suffix tokens (`.` and `b`), so counting
  // Nodes alone would wrongly treat `a.b` as a bare primary and
  // drop the `.b`.
  if (node.children.length == 1) {
    // A lone `super` token is a bare `Super` primary (no Node child to
    // pass through — `nodes` is empty here, so we must intercept it).
    if (firstChild is Token && firstChild.value == 'super') {
      return jsast.Super(cv: firstChild.cv);
    }
    return _convertExpression(nodes[0]); // primary_expression pass-through
  }

  // Suffix chain: `primary { DOT NAME | LBRACKET expr RBRACKET }`.
  //
  // The grammar's `member_expression = primary_expression { … }`
  // repetition produces a FLAT child list — the primary Node
  // followed by an arbitrary number of `.NAME` and `[expr]`
  // suffixes (e.g. `a.b.c`, `a[0].b`, `a.b[c].d`). We walk the raw
  // children left-to-right, folding each suffix onto the growing
  // `base`, exactly as `_convertOptionalChainExpression` does for
  // its base member_expression.
  final children = node.children;

  // The base is either a primary_expression (`a`, `a.b`, `a[k]` …) or the
  // argumented `new` form `"new" member_expression arguments` (`new X(a,b)`).
  // We compute the starting `base` and the index `i` where the suffix chain
  // (`.NAME` / `[expr]`) begins, then the shared loop below folds any suffix
  // (so `new X().y` and `new X()[k]` fold correctly).
  late jsast.Expression base;
  late int i;
  if (firstChild is Token && firstChild.value == 'new') {
    // children: [Token("new"), Node(member_expression callee),
    //            Node(arguments), <optional .NAME / [expr] suffixes>].
    // The callee is the first Node child; the argument list is the first
    // `arguments`-rule Node. Construct the `NewExpression` and resume the
    // suffix walk just after the arguments node.
    ASTNode? calleeNode;
    for (final c in children) {
      if (c is ASTNode) {
        calleeNode = c;
        break;
      }
    }
    var argsIdx = -1;
    for (var j = 0; j < children.length; j++) {
      final c = children[j];
      if (c is ASTNode && c.ruleName == 'arguments') {
        argsIdx = j;
        break;
      }
    }
    if (calleeNode == null || argsIdx < 0) {
      _internal(
        node,
        'member_expression: `new` form missing callee or arguments',
      );
    }
    final callee = _convertExpression(calleeNode);
    final argsNode = children[argsIdx] as ASTNode;
    final arguments = _convertArguments(argsNode);
    base = jsast.NewExpression(callee: callee, arguments: arguments);
    i = argsIdx + 1;
  } else if (firstChild is Token && firstChild.value == 'super') {
    // `super` base — a bare token, so the suffix chain (`.NAME` / `[expr]`
    // / call `arguments`) begins at index 1. `super.m`, `super[k]` and
    // `super(a)` all fold from here exactly like an identifier base.
    base = jsast.Super(cv: firstChild.cv);
    i = 1;
  } else {
    // A plain primary base — always the first child Node.
    if (firstChild is! ASTNode) {
      _internal(node, 'member_expression: expected primary base');
    }
    base = _convertExpression(firstChild);
    i = 1;
  }

  while (i < children.length) {
    final child = children[i];
    if (child is Token && child.value == '.') {
      // `.NAME` / `.identifier_name` — non-computed (dot) property access.
      final propName = _extractIdentName(
        i + 1 < children.length ? children[i + 1] : null,
      );
      if (propName == null) {
        _internal(node, 'member_expression.dot: missing property name');
      }
      base = jsast.MemberExpression(
        object: base,
        property: jsast.Identifier(name: propName),
        computed: false,
      );
      i += 2; // consume DOT + NAME (or identifier_name)
    } else if (child is Token && child.value == '[') {
      // `[expr]` — computed property access.
      // The key is the next Node child; skip to it.
      ASTNode? keyNode;
      for (var j = i + 1; j < children.length; j++) {
        if (children[j] is ASTNode) {
          keyNode = children[j] as ASTNode;
          break;
        }
      }
      if (keyNode == null) {
        _internal(node, 'member_expression.computed: missing key');
      }
      final key = _convertExpression(keyNode);
      base = jsast.MemberExpression(
        object: base,
        property: key,
        computed: true,
      );
      // Advance past `[ … ]`: find the matching RBRACKET.
      i += 1;
      while (i < children.length) {
        final c = children[i];
        final isRbracket = c is Token && c.value == ']';
        i += 1;
        if (isRbracket) break;
      }
    } else if (child is ASTNode && child.ruleName == 'template_literal') {
      // `` <base>`...` `` — a tagged template: the accumulated `base`
      // becomes the tag, and the `template_literal` becomes the quasi.
      // Reuse `_convertTemplateLiteral` for the quasi — a
      // tagged template is structurally "an expression applied to a
      // template", so nothing new is parsed here. Wrapping continues the
      // suffix walk, so `` a`x`.length `` and `` a`x`() `` chain naturally.
      final quasi = _convertTemplateLiteral(child);
      base = jsast.TaggedTemplateExpression(tag: base, quasi: quasi);
      i += 1;
    } else {
      // RBRACKET / NAME already consumed by their openers, and
      // any stray token is skipped defensively.
      i += 1;
    }
  }

  return base;
}

// -------------------------------------------------------------------------
// primary_expression
// -------------------------------------------------------------------------

jsast.Expression _convertPrimaryExpression(ASTNode node) {
  // primary_expression = "this" | NAME | NUMBER | BIGINT | STRING | REGEX
  //                    | "true" | "false" | "null" | array_literal
  //                    | object_literal | LPAREN expression RPAREN
  //                    | function_expression | generator_expression | ...
  //
  // Alternation: the parser's children are either a single Node (for rule
  // references like array_literal, object_literal, parenthesized expr) or
  // a single Token (for terminal alternatives like NAME, NUMBER, STRING,
  // keyword "true", keyword "false", keyword "null").
  //
  // Parenthesized `(expr)` produces [Token("("), Node("expression"), Token(")")]
  // — not a single child — so we handle it via the paren-detection path.

  // First: look for a child Node. Parenthesized expr has a Node but also
  // Tokens; non-paren rule refs have only a single Node.
  final nodes = _nodeChildren(node);
  if (nodes.length == 1 && !_hasToken(node, '(')) {
    return _convertExpression(nodes[0]);
  }
  // Parenthesized expression: (expr)
  if (_hasToken(node, '(')) {
    if (nodes.isNotEmpty) {
      return _convertExpression(nodes.first);
    }
  }

  // Token leaf: a single token child.
  for (final c in node.children) {
    if (c is Token) {
      return _convertPrimaryToken(c, node);
    }
  }

  _internal(node, 'primary_expression: unrecognised shape');
}

/// Split a raw regex literal token `/pattern/flags` into `(pattern, flags)`.
///
/// The lexer hands us the ENTIRE literal as one string, delimiters included:
/// `/a\/b/gi` → pattern `a\/b`, flags `gi`. Finding the *closing* delimiter is
/// not a simple "second `/`": a `/` may appear literally inside the pattern
/// when it is backslash-escaped (`\/`) or inside a character class (`[/]`),
/// and neither ends the pattern. We therefore scan character by character:
///
/// ```text
///   state          '/' means…              example
///   ───────────    ─────────────────────   ───────────
///   normal         CLOSE the pattern       /ab/  → close after `ab`
///   after '\'      literal, keep scanning  /a\/b/ → the `\/` is literal
///   inside '[...]' literal, keep scanning  /[/]/  → the `/` is a class member
/// ```
///
/// Per ECMA-262 a `RegularExpressionClass` (`[...]`) is opened by an unescaped
/// `[` and closed by an unescaped `]`; a `/` inside it does NOT terminate the
/// literal (`/[/]/` is a valid regex matching a single slash). A `\` escapes
/// the very next character in either state. We honour both so the delimiter we
/// pick is the true closing `/`.
///
/// Returns null if the token is malformed (does not start with `/`, or has no
/// closing `/`) — the caller turns that into a bridge internal error rather
/// than silently mis-splitting.
///
/// Public within `src/` (not barrel-exported) so the mirror suite can
/// unit-test it directly, as the reference does; the reference keeps it
/// private to its module with in-module tests.
({String pattern, String flags})? splitRegexLiteral(String raw) {
  // Must open with a delimiter; anything else is not a regex literal token.
  if (!raw.startsWith('/')) {
    return null;
  }

  var i = 1; // skip the opening '/'
  var inClass = false; // inside a `[...]` character class?
  int? close;
  while (i < raw.length) {
    final unit = raw.codeUnitAt(i);
    if (unit == 0x5C /* \ */) {
      // A backslash escapes the next unit in BOTH states. Skip both so an
      // escaped delimiter (`\/`) or escaped bracket (`\[`, `\]`) is inert.
      i += 2;
      continue;
    } else if (unit == 0x5B /* [ */ && !inClass) {
      inClass = true;
    } else if (unit == 0x5D /* ] */ && inClass) {
      inClass = false;
    } else if (unit == 0x2F /* / */ && !inClass) {
      // The closing delimiter: an unescaped `/` OUTSIDE a character class.
      close = i;
      break;
    }
    i += 1;
  }

  if (close == null) return null;
  // `pattern` is between the delimiters; `flags` is everything after the
  // closing `/`. Slicing on ASCII `/`/`\`/`[`/`]` boundaries is safe:
  // every index we key on is a single-unit ASCII position, and any
  // multi-unit sequence in the pattern is copied through untouched.
  final pattern = raw.substring(1, close);
  final flags = raw.substring(close + 1);
  return (pattern: pattern, flags: flags);
}

/// Convert a single-token primary expression.
///
/// In the Dart token model the kind rides the `type` string directly:
/// `NUMBER`, `STRING`, `NAME`, `KEYWORD`, `BIGINT`, `REGEX`.
jsast.Expression _convertPrimaryToken(Token t, ASTNode ctx) {
  // Value-based checks first (keywords: this, true, false, null, undefined).
  //
  // These MUST be gated on the token TYPE: only an identifier-like token
  // (`NAME`/`KEYWORD`) may be reinterpreted as one of these keyword primaries.
  // A `STRING`/`NUMBER` *literal* token whose text happens to equal a keyword
  // — a string whose content is `this`/`true`/`false`/`null`/`undefined`, or
  // the value `"true"` in source — is NOT that keyword and must flow to the
  // type-discriminant arms below (`STRING` → `StringLiteral`, etc.).
  // Without this gate `f("true")` mis-encodes to `f(true)` and `f("this")` to
  // `f(this)` — a hard miscompile: a string argument silently becomes a
  // boolean / the `this` value.
  if (t.type == 'NAME' || t.type == 'KEYWORD') {
    switch (t.value) {
      case 'this':
        return jsast.ThisExpression(cv: t.cv);
      case 'null':
        return jsast.NullLiteral(cv: t.cv);
      case 'undefined':
        return jsast.UndefinedLiteral(cv: t.cv);
      case 'true':
        return jsast.BooleanLiteral(cv: t.cv, value: true);
      case 'false':
        return jsast.BooleanLiteral(cv: t.cv, value: false);
    }
  }

  // BIGINT.
  if (t.type == 'BIGINT') {
    final raw = t.value;
    final value = raw.endsWith('n') ? raw.substring(0, raw.length - 1) : raw;
    return jsast.BigIntLiteral(cv: t.cv, value: value, raw: raw);
  }

  // REGEX. The lexer emits the ENTIRE literal as one token whose `value` is
  // `/pat/flags` (escapes and char-class contents preserved verbatim, e.g.
  // `/a\/b/gi`). We split it into `pattern` and `flags` around the CLOSING `/`
  // so the emitter can round-trip it as a `RegExpLiteral`. Without this arm the
  // catch-all below would mis-encode the whole literal as an `Identifier`
  // named `/pat/flags`, which the emitter then prints as raw text — a latent
  // miscompile if the identifier were ever renamed or folded.
  if (t.type == 'REGEX') {
    final split = splitRegexLiteral(t.value);
    if (split == null) {
      throw BridgeError.internalError(
        ctx.ruleName,
        "malformed regex literal token '${t.value}'",
      );
    }
    final pattern = split.pattern;
    final flags = split.flags;
    // Defence-in-depth (debug builds): the split must leave the `pattern`
    // free of raw line terminators (ECMA-262 forbids them in a regex
    // literal) and the `flags` restricted to the valid ES set `dgimsuy`.
    // The lexer already enforces both; these asserts catch any future
    // lexer/grammar drift before a malformed literal reaches the emitter.
    assert(
      !pattern.contains('\n') && !pattern.contains('\r'),
      'regex pattern must not contain a raw line terminator: $pattern',
    );
    assert(
      flags.runes.every('dgimsuy'.runes.contains),
      'regex flags must be a subset of [dgimsuy]: $flags',
    );
    return jsast.RegExpLiteral(cv: t.cv, pattern: pattern, flags: flags);
  }

  // Standard terminal types via the type discriminant.
  switch (t.type) {
    case 'NUMBER':
      final val = _parseJsNumber(t.value);
      if (val == null) {
        throw BridgeError.internalError(
          ctx.ruleName,
          "failed to parse numeric literal '${t.value}'",
        );
      }
      return jsast.NumericLiteral(cv: t.cv, value: val, raw: t.value);
    case 'STRING':
      final raw = t.value;
      final value = _decodeStringEscapes(raw);
      return jsast.StringLiteral(cv: t.cv, value: value, raw: raw);
    case 'NAME':
      // Plain identifier (variable name or non-keyword reference).
      return jsast.Identifier(cv: t.cv, name: t.value);
    case 'KEYWORD':
      // Context keyword used as an expression (e.g. `undefined` is not
      // reserved in ES5 and is tokenised as Name, but other keywords
      // like `super`, `new.target` land here; those are Phase 2/3).
      throw BridgeError.unsupportedSyntax(
        'keyword-expression:${t.value}',
        _loc(ctx),
      );
  }

  // Fallback: treat as identifier (catches edge cases like regex literals
  // that look like punctuation in some grammars).
  return jsast.Identifier(cv: t.cv, name: t.value);
}

// =========================================================================
// Literals
// =========================================================================

jsast.Expression _convertArrayLiteral(ASTNode node) {
  // array_literal = LBRACKET [ element_list ] RBRACKET ;
  // element_list  = [ ELLIPSIS ] assignment_expression
  //                 { COMMA [ ELLIPSIS ] assignment_expression } [ COMMA ] ;
  //
  // ELISIONS (array holes). A comma that is NOT preceded by an element since
  // the previous comma (or the start) marks a HOLE: `[1,,3]` is `[1, <hole>, 3]`
  // of length 3, NOT `[1, 3]` of length 2. The distinction is observable —
  // `[1,,3].length === 3` and `1 in [1,,3] === false`, whereas `[1,3].length
  // === 2` and `1 in [1,3] === true` — so dropping a hole is a miscompile.
  //
  // The grammar keeps every comma as a Token child of `element_list`, but
  // `_nodeChildren` strips Token children, so iterating `_nodeChildren` would
  // never see the commas and would silently drop every hole. We therefore walk
  // the RAW children of `element_list` here.
  //
  // `expectElement` is true at the start and immediately after each comma. A
  // comma seen while it is still true means the slot before that comma was
  // empty → push a hole. A lone *trailing* comma after an element is NOT a hole
  // (`[1,2,]` is length 2): the loop simply ends with `expectElement == true`
  // and pushes nothing more.
  final elements = <jsast.Expression?>[];
  for (final n in _nodeChildren(node)) {
    if (n.ruleName == 'element_list') {
      var expectElement = true;
      for (final c in n.children) {
        if (c is Token && c.value == ',') {
          if (expectElement) {
            elements.add(null);
          }
          expectElement = true;
        } else if (c is Token && c.value == '...') {
          // A spread `[...x]` as a sibling token here is not supported
          // (the nested form is handled below).
          throw BridgeError.unsupportedSyntax('SpreadElement', _loc(n));
        } else if (c is Token) {
          // stray token: ignore
        } else if (c is ASTNode) {
          final elem = c;
          if (_hasToken(elem, '...')) {
            // Spread element `[...x]`. The `spread_element` node wraps the
            // ELLIPSIS token and the inner assignment_expression;
            // `_nodeChildren` strips the token, leaving the single expression
            // Node.
            final inner = _nodeChildren(elem);
            if (inner.isEmpty) {
              _internal(elem, 'spread element: missing expression');
            }
            elements.add(
              jsast.SpreadElement(
                argument: _convertExpression(inner.first),
              ),
            );
            expectElement = false;
            continue;
          }
          // `elem` is the `assignment_expression` for this
          // slot. Convert it WHOLE: unwrapping to the first child would, for an
          // assignment element, grab only the LHS and drop `= rhs`,
          // miscompiling `[x=1]` into `[x]` (and `[a=1,b]` into `[a,b]`).
          // `_convertExpression` dispatches `assignment_expression` correctly
          // for both the plain (`[x]`) and assignment (`[x=1]`) cases.
          elements.add(_convertExpression(elem));
          expectElement = false;
        }
      }
    } else if (n.ruleName.contains('expression')) {
      // Single-element array with no `element_list` wrapper — no commas, so
      // no holes are possible.
      elements.add(_convertExpression(n));
    }
  }
  return jsast.ArrayExpression(elements: elements);
}

jsast.Expression _convertObjectLiteral(ASTNode node) {
  // object_literal = LBRACE [ property_definition { COMMA property_definition } ] RBRACE
  final nodes = _nodeChildren(node);
  final properties = <jsast.ObjectMember>[];
  for (final n in nodes) {
    if (n.ruleName == 'property_definition') {
      // A `property_definition` is either a normal member (`k: v`,
      // shorthand `{x}`, getter/setter) or an **object spread** `...expr`
      // (ES2018). Dumping the parse tree shows the spread form nests one
      // level deeper than the call/array spread: the `property_definition`
      // holds a single `object_spread_property` Node child whose own
      // children are `[ Token("..."), Node(assignment_expression) ]`.
      // (The call/array spread's ELLIPSIS sits directly under
      // `spread_element` — a different rule.) So we detect the spread by
      // that inner rule name, not `_hasToken` on `property_definition`.
      final spread = _firstWhereOrNull(
        _nodeChildren(n),
        (c) => c.ruleName == 'object_spread_property',
      );
      if (spread != null) {
        // `_nodeChildren` strips the ELLIPSIS token, leaving the single
        // `assignment_expression`. Reuse `SpreadElement` (the same node
        // the call/array spread uses).
        final argNodes = _nodeChildren(spread);
        if (argNodes.isEmpty) {
          _internal(spread, 'object spread: no argument expression');
        }
        final argument = _convertExpression(argNodes.first);
        properties.add(
          jsast.SpreadMember(jsast.SpreadElement(argument: argument)),
        );
      } else {
        properties.add(jsast.PropertyMember(_convertPropertyDefinition(n)));
      }
    }
  }
  return jsast.ObjectExpression(properties: properties);
}

jsast.Property _convertPropertyDefinition(ASTNode node) {
  // property_definition = property_name COLON assignment_expression
  //                     | method_definition
  //                     | async_method
  //                     | NAME  (shorthand)
  //
  // The ELLIPSIS spread form `...expr` is NOT handled here —
  // `_convertObjectLiteral` detects it and builds [jsast.SpreadMember]
  // directly, since a spread is a *member* but not a `Property`. This fn only
  // sees plain members.
  final nodes = _nodeChildren(node);
  if (nodes.length == 2) {
    // property_name : value
    final keyN = nodes[0];
    final valN = nodes[1];
    final key = _convertPropertyKey(keyN);
    final value = _convertExpression(valN);
    // A computed key `[expr]` bridges to [jsast.ExpressionKey];
    // the `computed` flag tracks exactly that variant.
    final computed = key is jsast.ExpressionKey;
    return jsast.Property(
      key: key,
      value: value,
      kind: jsast.PropertyKind.init,
      shorthand: false,
      computed: computed,
      method: false,
    );
  }
  if (nodes.length == 1) {
    final child = nodes[0];
    if (child.ruleName == 'method_definition' ||
        child.ruleName == 'async_method') {
      final m = _convertMethodDefinition(child, false);
      final jsast.PropertyKind kind;
      final bool method;
      switch (m.kind) {
        case jsast.MethodKind.get:
          kind = jsast.PropertyKind.get;
          method = false;
        case jsast.MethodKind.set:
          kind = jsast.PropertyKind.set;
          method = false;
        case jsast.MethodKind.constructor:
        case jsast.MethodKind.method:
          kind = jsast.PropertyKind.init;
          method = true;
      }
      return jsast.Property(
        cv: m.cv,
        key: m.key,
        value: m.value,
        kind: kind,
        computed: m.computed,
        shorthand: false,
        method: method,
      );
    }
  }
  if (nodes.isEmpty) {
    // Shorthand NAME property: { x } == { x: x }
    String? name;
    for (final c in node.children) {
      if (c is Token) {
        name = c.value;
        break;
      }
    }
    if (name == null) _internal(node, 'property_definition: missing name');
    final id = jsast.Identifier(name: name);
    return jsast.Property(
      key: jsast.IdentifierKey(jsast.Identifier(name: name)),
      value: id,
      kind: jsast.PropertyKind.init,
      shorthand: true,
      computed: false,
      method: false,
    );
  }
  _unsupported(node);
}

jsast.PropertyKey _convertPropertyKey(ASTNode node) {
  // property_name = NAME | STRING | NUMBER | LBRACKET assignment_expression RBRACKET
  //
  // CRITICAL — the terminal token *kind* (NAME / NUMBER / STRING) lives in the
  // `type` discriminant. An earlier version of the reference matched on the
  // wrong discriminant, so a STRING or NUMBER key NEVER matched and fell
  // straight through to the NAME fallback — emitting EVERY quoted key as a
  // BARE identifier built from the un-decoded token text. Concretely that
  // miscompiled:
  //
  //   {"a-b":1}        →  {a-b:1}        // SyntaxError: `-` not in an ident
  //   {"a b":1}        →  {a b:1}        // SyntaxError: space not in an ident
  //   {"x\ty":1}       →  {x\ty:1}       // SyntaxError: stray escape chars
  //   {"__proto__":1}  →  {__proto__:1}  // WORSE: own property silently became
  //                                      // the prototype setter — a DIFFERENT
  //                                      // object at runtime.
  //
  // We switch on `type`, exactly mirroring `_convertPrimaryToken`, and
  // decode string keys through `_decodeStringEscapes` so the key's `value`
  // holds the real property name. The quote-vs-bare *emission* choice is then
  // made soundly in the emitter, which only drops the quotes when the decoded
  // name is a valid identifier (and never for `__proto__`).
  // A **computed** key `[expr]` — the `property_name` wraps the key expression
  // between `[` and `]`. Convert the inner expression to
  // [jsast.ExpressionKey]; the emitter re-brackets it. The inner node is an
  // `assignment_expression` (the same node a field initializer uses), routed
  // through the shared `_convertExpression`, so any unmodelled key expression
  // DECLINES (safe WHITESPACE_ONLY fallback) rather than mis-emit.
  if (_hasToken(node, '[')) {
    final inner = _nodeChildren(node);
    if (inner.isEmpty) {
      _internal(node, 'computed key: missing key expression');
    }
    return jsast.ExpressionKey(_convertExpression(inner.first));
  }
  for (final c in node.children) {
    if (c is ASTNode &&
        (c.ruleName == 'reserved_word' || c.ruleName == 'identifier_name')) {
      final name = _leftmostToken(c);
      if (name != null) {
        return jsast.IdentifierKey(jsast.Identifier(name: name));
      }
    } else if (c is Token) {
      switch (c.type) {
        case 'STRING':
          final raw = c.value;
          final value = _decodeStringEscapes(raw);
          return jsast.StringLiteralKey(
            jsast.StringLiteral(value: value, raw: raw),
          );
        case 'NUMBER':
          final val = _parseJsNumber(c.value) ?? 0.0;
          return jsast.NumericLiteralKey(
            jsast.NumericLiteral(value: val, raw: c.value),
          );
        // NAME / KEYWORD (reserved words ARE legal property names, e.g.
        // `{if: 1}`) and any other terminal: a bare identifier key.
        default:
          return jsast.IdentifierKey(jsast.Identifier(name: c.value));
      }
    }
  }
  _internal(node, 'property_name: no key token');
}

// =========================================================================
// String / number utilities
// =========================================================================

/// Parse a JavaScript numeric literal string to a double, handling all JS
/// radix forms so no literal produces a silently-wrong value.
///
/// Returns null when the literal is malformed (including radix overflow
/// past 2^64 - 1, matching the reference's `u64` bound).
double? _parseJsNumber(String s) {
  // Strip numeric separators (ES2021): `1_000` → `1000`
  final cleaned = s.replaceAll('_', '');
  // Hex: 0x / 0X
  if (cleaned.startsWith('0x') || cleaned.startsWith('0X')) {
    return _parseRadixToDouble(cleaned.substring(2), 16);
  }
  // Binary: 0b / 0B
  if (cleaned.startsWith('0b') || cleaned.startsWith('0B')) {
    return _parseRadixToDouble(cleaned.substring(2), 2);
  }
  // Octal: 0o / 0O (modern) or legacy 0NNN (digits only, first digit is 0)
  if (cleaned.startsWith('0o') || cleaned.startsWith('0O')) {
    return _parseRadixToDouble(cleaned.substring(2), 8);
  }
  // Legacy octal: 0NNN (all octal digits, no decimal point)
  if (cleaned.startsWith('0') &&
      cleaned.length > 1 &&
      !cleaned.contains('.') &&
      !cleaned.toLowerCase().contains('e') &&
      _isAllOctalDigits(cleaned.substring(1))) {
    return _parseRadixToDouble(cleaned.substring(1), 8);
  }
  // Decimal / float / scientific.
  return double.tryParse(cleaned);
}

bool _isAllOctalDigits(String s) {
  if (s.isEmpty) return false;
  for (var i = 0; i < s.length; i++) {
    final unit = s.codeUnitAt(i);
    // ASCII digit and < '8'.
    if (unit < 0x30 || unit > 0x37) return false;
  }
  return true;
}

/// Parse radix digits to a double, matching the reference's `u64` range:
/// values past 2^64 - 1 (or malformed digits) yield null.
double? _parseRadixToDouble(String digits, int radix) {
  if (digits.isEmpty) return null;
  final small = int.tryParse(digits, radix: radix);
  if (small != null) return small.toDouble();
  // Past int64 range: BigInt covers up to the u64 bound exactly.
  final big = BigInt.tryParse(digits, radix: radix);
  if (big == null || big.isNegative) return null;
  if (big.bitLength > 64) return null;
  return double.tryParse(big.toString());
}

/// Decode the escape sequences in the interior of a JS string token.
/// Returns the unescaped content (e.g. `hello\nworld` → `hello` + newline + `world`).
///
/// The input is the token's `value` **as the GrammarLexer delivers it**, and the
/// GrammarLexer has already stripped the surrounding quotes (every `*STRING`
/// token whose match is quoted loses its delimiters). So this function
/// must NOT strip quotes itself:
///
/// ```text
///   source       token value   old (stripped again)       now
///   ----------   -----------   ------------------------   -----
///   '"'          "             raw[1..0] → PANIC          "
///   "'"          '             raw[1..0] → PANIC          '
///   '"abc"'      "abc"         abc   (value miscompile)   "abc"
///   ""           (empty)       (empty)                    (empty)
/// ```
///
/// A one-character interior that happens to be a quote both "starts and ends"
/// with that quote, so the old re-strip sliced `raw[1..0]` and panicked; a
/// longer interior wrapped in matching quotes silently lost them. Neither shape
/// can ever be a legitimately-quoted token here, so the strip is gone outright.
String _decodeStringEscapes(String s) {
  final result = StringBuffer();
  final runes = s.runes.toList();
  var i = 0;
  int? peek() => i < runes.length ? runes[i] : null;
  int? take() => i < runes.length ? runes[i++] : null;

  bool isOctalDigit(int r) => r >= 0x30 && r <= 0x37; // '0'..'7'
  int? parseHex(String hex) {
    if (hex.isEmpty) return null;
    // `int.tryParse` accepts a leading `-`, which the reference's
    // `from_str_radix` rejects (it only tolerates `+`). Mirror that exactly.
    if (hex.startsWith('-')) return null;
    final v = int.tryParse(hex, radix: 16);
    if (v == null || v < 0 || v > 0x10FFFF) return null;
    // Reject UTF-16 surrogates, which `char::from_u32` rejects.
    if (v >= 0xD800 && v <= 0xDFFF) return null;
    return v;
  }

  while (true) {
    final c = take();
    if (c == null) break;
    if (c != 0x5C /* \ */) {
      result.writeCharCode(c);
      continue;
    }
    final e = take();
    if (e == null) {
      result.write(r'\');
      break;
    }
    switch (e) {
      case 0x6E: // n
        result.write('\n');
      case 0x72: // r
        result.write('\r');
      case 0x74: // t
        result.write('\t');
      case 0x5C: // \
        result.write(r'\');
      case 0x27: // '
        result.write("'");
      case 0x22: // "
        result.write('"');
      // Legacy octal escape `\NNN` (ECMAScript Annex B.1.2) — one to three
      // octal digits. `\0`→NUL, `\101`→'A', `\012`→'\n'. The reference
      // Closure Compiler reads UP TO THREE octal digits regardless of the
      // leading digit (value 0..=0o777=511), NOT the ECMAScript Annex B
      // two-digit cap for a leading 4-7: `\401`→U+0101, `\777`→U+01FF.
      // Byte-identity requires we match Closure.
      case >= 0x30 && <= 0x37: // '0'..'7'
        var value = e - 0x30;
        for (var k = 0; k < 2; k++) {
          final next = peek();
          if (next != null && isOctalDigit(next)) {
            value = value * 8 + (next - 0x30);
            take();
          } else {
            break;
          }
        }
        // `value` is at most 0o777 = 511, always a valid scalar.
        result.writeCharCode(value);
      // NonOctalDecimalEscapeSequence (ECMAScript Annex B.1.2): `\8` and
      // `\9` are NOT octal escapes — in sloppy-mode string literals the
      // backslash is simply dropped and the decimal digit is kept:
      // `"\8"` → "8", `"\9"` → "9".
      case 0x38: // '8'
      case 0x39: // '9'
        result.writeCharCode(e);
      case 0x62: // b
        result.writeCharCode(0x08);
      case 0x66: // f
        result.writeCharCode(0x0C);
      case 0x76: // v
        result.writeCharCode(0x0B);
      // \xHH — two hex digits.
      case 0x78: // x
        final hex = String.fromCharCodes([
          for (var k = 0; k < 2; k++) take() ?? -1,
        ].where((r) => r >= 0));
        // NOTE: take exactly two when available; a missing digit shortens
        // the take, matching `chars.take(2)`.
        final v = parseHex(hex);
        if (v != null) {
          result.writeCharCode(v);
        } else {
          result.write(r'\x');
          result.write(hex);
        }
      // \uXXXX or \u{XXXXX} — Unicode escapes.
      case 0x75: // u
        if (peek() == 0x7B /* { */) {
          take(); // consume '{'
          final hexBuf = StringBuffer();
          while (true) {
            final r = peek();
            if (r == null || r == 0x7D /* } */) break;
            hexBuf.writeCharCode(take()!);
          }
          // Consume the closing `}` when present (matching `take_while`,
          // which consumes the failing element).
          if (peek() == 0x7D) take();
          final hex = hexBuf.toString();
          final v = parseHex(hex);
          if (v != null) {
            result.writeCharCode(v);
          } else {
            result.write(r'\u{');
            result.write(hex);
            result.write('}');
          }
        } else {
          final hex = String.fromCharCodes([
            for (var k = 0; k < 4; k++) take() ?? -1,
          ].where((r) => r >= 0));
          final v = parseHex(hex);
          if (v != null) {
            result.writeCharCode(v);
          } else {
            result.write(r'\u');
            result.write(hex);
          }
        }
      // Line continuation: backslash followed by newline. Note only the
      // single `\n`/`\r` is consumed — a `\r\n` pair leaves the `\n` to be
      // emitted literally, matching the reference exactly.
      case 0x0A: // \n
      case 0x0D: // \r
        break;
      // Any other escape is a NonEscapeCharacter (ECMAScript IdentityEscape):
      // the backslash is dropped and the character is kept, so `"\q"` → "q",
      // `"\/"` → "/", `"\<"` → "<", etc.
      default:
        result.writeCharCode(e);
    }
  }
  return result.toString();
}
