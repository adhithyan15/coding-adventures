/// Walk a generic tree → typed Twig AST.
///
/// The engine emits one node per non-terminal — wrappers like `expr`
/// / `compound` / `name_or_signature` exist to keep the grammar
/// readable but carry no semantic content. This module lifts each
/// meaningful subtree into one of the typed nodes from [ast.dart].
///
/// | Grammar production                | Typed AST     |
/// |-------------------------------|---------------|
/// | `(define name expr)`           | `Define+Expr` |
/// | `(define (name args) body+)`   | `Define+Lambda` |
/// | `'foo` / `(quote foo)`         | `SymLit`      |
/// | `(if c t e)`                   | `If`          |
/// | `(let ((x 1) (y 2)) body+)`    | `Let`         |
/// | `(lambda (p) body+)`           | `Lambda`      |
/// | `(fn arg0 arg1 ...)`           | `Apply`       |
/// | `(match e arm+)`               | `Match`       |
/// | `(type Name expr)`             | `TypeAlias`   |
/// | `(record Name fields)`         | `RecordDef`   |
/// | `(union Name variants)`        | `UnionDef`    |
///
/// Both quote forms (`'foo` and `(quote foo)`) collapse to a single
/// [SymLit]; `define`-sugar lowers to `Define { Lambda }` so
/// downstream code only ever sees the lambda shape.
///
/// Public surface mirrors the reference: it declares this a `pub
/// mod` and re-exports `extract_program`,
/// `check_membership_int_count`, and the two limits. The barrel
/// re-exports those; white-box tests import this file directly.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;

import 'ast.dart';
import 'budgets.dart';
import 'errors.dart';

/// Maximum AST-nesting depth the extractor will descend.
///
/// 256 is far above any realistic Twig program (hand-written code is
/// single-digit-deep) while keeping a comfortable margin under the
/// typical 2 MiB OS thread stack on macOS.
const int maxAstDepth = 256;

/// Maximum number of integer values allowed in a `(Member int (...))`
/// refinement-type annotation.
///
/// Each value lowers to one equality predicate, and all equalities
/// are wrapped in an `Or`. Capping at parse time is the cheapest
/// defence against adversarial blowup. 256 is generous for any
/// realistic enum-style refinement while preventing it.
const int maxMembershipIntValues = 256;

/// Validate that a `(Member int (...))` annotation contains at most
/// [maxMembershipIntValues] values.
void checkMembershipIntCount(int count, int line, int column) {
  if (count > maxMembershipIntValues) {
    throw TwigParseError(
        message: '(Member ...) annotation has $count values but the '
            'maximum is $maxMembershipIntValues; split into smaller '
            'membership sets or use a Range annotation instead',
        line: line,
        column: column);
  }
}

/// True iff [child] is a raw [Token] whose grammar name equals [name].
bool _isTokenNamed(Object child, String name) =>
    child is Token && child.type == name;

/// Filter to only the nested [ASTNode] children, dropping bare
/// punctuation tokens.
List<ASTNode> _astChildren(ASTNode node) => [
      for (final c in node.children)
        if (c is ASTNode) c,
    ];

/// Best-effort source-position extraction. Falls back to (1, 1) if
/// the node has no recorded position.
(int, int) _pos(ASTNode node) => (node.startLine ?? 1, node.startColumn ?? 1);

/// Find the first child token matching [name].
Token? _firstTokenNamed(ASTNode node, String name) {
  for (final c in node.children) {
    if (c is Token && c.type == name) return c;
  }
  return null;
}

/// Collect every child token of the given grammar name, in order.
List<Token> _tokensNamed(ASTNode node, String name) => [
      for (final c in node.children)
        if (c is Token && c.type == name) c,
    ];

/// Parse an i64 exactly as the reference's `str::parse::<i64>` does:
/// optional sign, ASCII digits, nothing else. `int.tryParse` alone
/// is more lenient (it takes `0x…` hex and surrounding whitespace),
/// which only matters for hand-built trees — the lexer never emits
/// those shapes — but exactness is cheap here.
int? _parseI64(String text) {
  if (!RegExp(r'^[+-]?[0-9]+$').hasMatch(text)) return null;
  return int.tryParse(text);
}

/// Bail out once [depth] exceeds [maxAstDepth], defending against
/// pathological input that produces an arbitrarily deep AST.
void _checkDepth(int depth, int line, int column) {
  if (depth > maxAstDepth) {
    throw TwigParseError(
        message: 'AST nesting exceeds MAX_AST_DEPTH ($maxAstDepth) — '
            'refusing to recurse further to avoid stack overflow',
        line: line,
        column: column);
  }
}

/// Convert a parsed `program` [ASTNode] into a typed [Program].
///
/// The first child may be a `module_form` (extracted into
/// [Program.moduleInfo]); subsequent children are `form`
/// non-terminals. Refuses oversized generated-name totals by
/// arithmetic before returning.
Program extractProgram(ASTNode root) {
  if (root.ruleName != 'program') {
    final (line, column) = _pos(root);
    throw TwigParseError(
        message: "expected 'program' root, got \"${root.ruleName}\"",
        line: line,
        column: column);
  }
  final forms = <Form>[];
  ModuleInfo? moduleInfo;

  for (final child in _astChildren(root)) {
    switch (child.ruleName) {
      case 'module_form':
        // If multiple module forms appear, the last one wins
        // (semantic duplicate-check is left to a later pass).
        moduleInfo = extractModuleForm(child);
      case 'form':
        forms.add(extractForm(child, 0));
      default:
        final (line, column) = _pos(child);
        throw TwigParseError(
            message:
                "unexpected program child: \"${child.ruleName}\"; expected 'module_form' or 'form'",
            line: line,
            column: column);
    }
  }
  final program = Program(forms: forms, moduleInfo: moduleInfo);
  // The generated-name budget: refuse an oversized program here, by
  // arithmetic, before any consumer formats one of them.
  checkGeneratedNames(program);
  return program;
}

/// Extract a `module_form` node into [ModuleInfo].
///
/// Grammar: `LPAREN "module" NAME { module_clause } RPAREN`, where a
/// clause is an export, import, or `(typed strict|lenient|off)`
/// list.
ModuleInfo extractModuleForm(ASTNode node) {
  final (line, column) = _pos(node);
  // The module name is the first NAME token.
  final nameTok = _firstTokenNamed(node, 'NAME');
  if (nameTok == null) {
    throw TwigParseError(
        message: '(module ...) missing module name',
        line: line,
        column: column);
  }
  final exports = <String>[];
  final imports = <String>[];
  TypedMode? typedMode;

  for (final clauseNode in _astChildren(node)) {
    if (clauseNode.ruleName != 'module_clause') continue;
    // Unwrap the single child of module_clause.
    for (final inner in _astChildren(clauseNode)) {
      switch (inner.ruleName) {
        case 'export_clause':
          for (final t in _tokensNamed(inner, 'NAME')) {
            exports.add(t.value);
          }
        case 'import_clause':
          for (final t in _tokensNamed(inner, 'NAME')) {
            imports.add(t.value);
          }
        case 'typed_clause':
          // (typed strict|lenient|off)
          final modeTok = _firstTokenNamed(inner, 'NAME');
          if (modeTok != null) {
            switch (modeTok.value) {
              case 'strict':
                typedMode = TypedMode.strict;
              case 'lenient':
                typedMode = TypedMode.lenient;
              case 'off':
                typedMode = TypedMode.off;
              default:
                throw TwigParseError(
                    message: '(typed ...) expects strict, lenient, '
                        'or off; got "${modeTok.value}"',
                    line: modeTok.line,
                    column: modeTok.column);
            }
          }
        default:
          break;
      }
    }
  }
  return ModuleInfo(
      name: nameTok.value,
      typedMode: typedMode,
      exports: exports,
      imports: imports);
}

/// Extract one `form` node: define | type_alias | record_def |
/// union_def | expr.
Form extractForm(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  _checkDepth(depth, line, column);
  final kids = _astChildren(node);
  if (kids.isEmpty) {
    throw TwigParseError(
        message: 'empty form node', line: line, column: column);
  }
  final inner = kids.first;
  switch (inner.ruleName) {
    case 'define':
      return extractDefine(inner, depth + 1);
    case 'type_alias':
      return extractTypeAlias(inner, depth + 1);
    case 'record_def':
      return extractRecordDef(inner, depth + 1);
    case 'union_def':
      return extractUnionDef(inner, depth + 1);
    case 'expr':
      return ExprForm(extractExpr(inner, depth + 1));
    default:
      throw TwigParseError(
          message: "unexpected form child: \"${inner.ruleName}\"",
          line: line,
          column: column);
  }
}

/// Convert a `type_annotation` grammar node into a [TypeExpr].
///
/// The grammar is fully recursive:
/// `type_annotation = LPAREN { type_annotation } RPAREN | NAME | INTEGER`.
TypeExpr extractTypeExpr(ASTNode node, int depth) {
  // Depth guard — belt-and-braces against adversarial input that
  // bypasses the parser's pre-scan (e.g. hand-built ASTs).
  final (line, column) = _pos(node);
  _checkDepth(depth, line, column);

  // Check for a leading LPAREN.
  final hasOuterParen = node.children.any((c) => _isTokenNamed(c, 'LPAREN'));

  if (!hasOuterParen) {
    // Single token: NAME or INTEGER.
    for (final child in node.children) {
      if (child is Token && child.type == 'NAME') {
        return TypeName(child.value);
      }
      if (child is Token && child.type == 'INTEGER') {
        final v = _parseI64(child.value);
        if (v == null) {
          throw TwigParseError(
              message:
                  'integer "${child.value}" in type expression does not fit in i64',
              line: child.line,
              column: child.column);
        }
        return TypeInt(v);
      }
    }
    final (l, c) = _pos(node);
    throw TwigParseError(
        message: 'type_annotation: expected NAME or INTEGER',
        line: l,
        column: c);
  }

  // Parenthesised: collect sub-nodes as a TypeExpr list.
  final items = <TypeExpr>[];
  for (final child in node.children) {
    if (child is Token && (child.type == 'LPAREN' || child.type == 'RPAREN')) {
      continue; // Skip brackets.
    }
    if (child is Token) {
      // A bare token inside a parenthesised type_annotation (the
      // grammar may inline a terminal).
      if (child.type == 'NAME') {
        items.add(TypeName(child.value));
      } else if (child.type == 'INTEGER') {
        final v = _parseI64(child.value);
        if (v == null) {
          throw TwigParseError(
              message:
                  'integer "${child.value}" in type expression does not fit in i64',
              line: child.line,
              column: child.column);
        }
        items.add(TypeInt(v));
      }
      // Skip other punctuation.
    } else if (child is ASTNode && child.ruleName == 'type_annotation') {
      items.add(extractTypeExpr(child, depth + 1));
    }
    // Skip unrecognised sub-nodes.
  }
  return TypeList(items);
}

/// Extract a LANG23 v1 [TypeAnnotation] from a `type_annotation`
/// grammar node, by first converting to a [TypeExpr] and then
/// recognising the three LANG23 shapes (bare names, `(Int lo hi)`,
/// `(Member int (…))`); anything else becomes [OpaqueType].
TypeAnnotation extractTypeAnnotation(ASTNode node) {
  final (line, column) = _pos(node);
  // Depth starts at 0 — the parser's pre-scan already caps nesting,
  // so fresh-context annotations are safe.
  late final TypeExpr typeExpr;
  try {
    typeExpr = extractTypeExpr(node, 0);
  } on TwigParseError catch (e) {
    throw TwigParseError(
        message: 'type annotation error: ${e.message}',
        line: e.line,
        column: e.column);
  }

  if (typeExpr is TypeName) {
    switch (typeExpr.name) {
      case 'int':
        return const UnrefinedInt();
      case 'any':
        return const AnyType();
      case 'bool':
        return const UnrefinedBool();
      default:
        return OpaqueType(typeExpr);
    }
  }

  if (typeExpr is TypeList) {
    final parts = typeExpr.items;
    // (Int lo hi) — range annotation. Both bounds must be plain
    // integers; anything else falls through to Opaque.
    if (parts.length == 3 &&
        parts[0] is TypeName &&
        (parts[0] as TypeName).name == 'Int' &&
        parts[1] is TypeInt &&
        parts[2] is TypeInt) {
      return RangeInt(
          lo: BigInt.from((parts[1] as TypeInt).value),
          hi: BigInt.from((parts[2] as TypeInt).value));
    }

    // (Member int (v0 v1 …)) — membership annotation. The inner
    // list must contain only integers.
    if (parts.length == 3 &&
        parts[0] is TypeName &&
        (parts[0] as TypeName).name == 'Member' &&
        parts[1] is TypeName &&
        (parts[1] as TypeName).name == 'int' &&
        parts[2] is TypeList) {
      final values = <BigInt>[];
      var allInts = true;
      for (final v in (parts[2] as TypeList).items) {
        if (v is TypeInt) {
          values.add(BigInt.from(v.value));
        } else {
          allInts = false;
          break;
        }
      }
      if (allInts) {
        checkMembershipIntCount(values.length, line, column);
        return MembershipInt(values: values);
      }
    }

    return OpaqueType(typeExpr);
  }

  // Bare integer in annotation position → opaque.
  return OpaqueType(typeExpr);
}

/// Extract a `type_alias` node: `(type Name type_annotation)`.
TypeAlias extractTypeAlias(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  _checkDepth(depth, line, column);

  final nameTok = _firstTokenNamed(node, 'NAME');
  if (nameTok == null) {
    throw TwigParseError(
        message: '(type ...) missing alias name', line: line, column: column);
  }

  ASTNode? found;
  for (final c in _astChildren(node)) {
    if (c.ruleName == 'type_annotation') {
      found = c;
      break;
    }
  }
  final annNode = found;
  if (annNode == null) {
    throw TwigParseError(
        message: '(type ...) missing type expression',
        line: line,
        column: column);
  }

  final expr = extractTypeExpr(annNode, depth + 1);

  return TypeAlias(name: nameTok.value, expr: expr, line: line, column: column);
}

/// Extract a `record_def` node: `(record Name { record_field })`.
RecordDef extractRecordDef(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  _checkDepth(depth, line, column);

  final nameTok = _firstTokenNamed(node, 'NAME');
  if (nameTok == null) {
    throw TwigParseError(
        message: '(record ...) missing type name', line: line, column: column);
  }

  final fields = <RecordField>[];
  for (final child in _astChildren(node)) {
    if (child.ruleName == 'record_field') {
      fields.add(extractRecordField(child));
    }
  }

  return RecordDef(
      name: nameTok.value, fields: fields, line: line, column: column);
}

/// Extract a `record_field` node: `(NAME COLON type_annotation)`.
RecordField extractRecordField(ASTNode node) {
  final (line, column) = _pos(node);

  final nameTok = _firstTokenNamed(node, 'NAME');
  if (nameTok == null) {
    throw TwigParseError(
        message: 'record field missing field name', line: line, column: column);
  }

  ASTNode? found;
  for (final c in _astChildren(node)) {
    if (c.ruleName == 'type_annotation') {
      found = c;
      break;
    }
  }
  final annNode = found;
  if (annNode == null) {
    throw TwigParseError(
        message: 'record field "${nameTok.value}" missing type annotation',
        line: line,
        column: column);
  }

  return RecordField(
      name: nameTok.value, typeAnnotation: extractTypeAnnotation(annNode));
}

/// Extract a `union_def` node: `(union Name { union_variant })`.
UnionDef extractUnionDef(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  _checkDepth(depth, line, column);

  final nameTok = _firstTokenNamed(node, 'NAME');
  if (nameTok == null) {
    throw TwigParseError(
        message: '(union ...) missing type name', line: line, column: column);
  }

  final variants = <UnionVariant>[];
  for (final child in _astChildren(node)) {
    if (child.ruleName == 'union_variant') {
      variants.add(extractUnionVariant(child));
    }
  }

  return UnionDef(
      name: nameTok.value, variants: variants, line: line, column: column);
}

/// Extract a `union_variant` node: `(NAME { record_field })`.
UnionVariant extractUnionVariant(ASTNode node) {
  final (line, column) = _pos(node);

  final nameTok = _firstTokenNamed(node, 'NAME');
  if (nameTok == null) {
    throw TwigParseError(
        message: 'union variant missing variant name',
        line: line,
        column: column);
  }

  final fields = <RecordField>[];
  for (final child in _astChildren(node)) {
    if (child.ruleName == 'record_field') {
      fields.add(extractRecordField(child));
    }
  }

  return UnionVariant(name: nameTok.value, fields: fields);
}

/// Extract a `define` node.
///
/// Distinguishes value-define (`(define name expr)`, optionally
/// annotated) from function-sugar (`(define (name params) body+)`,
/// which lowers to `Define { Lambda }`) by looking for an LPAREN
/// token among the signature's *direct* children.
Define extractDefine(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  _checkDepth(depth, line, column);
  final children = _astChildren(node);
  if (children.isEmpty) {
    throw TwigParseError(
        message: '(define ...) missing signature', line: line, column: column);
  }
  final sigNode = children.first;
  if (sigNode.ruleName != 'name_or_signature') {
    throw TwigParseError(
        message: "expected 'name_or_signature', got \"${sigNode.ruleName}\"",
        line: line,
        column: column);
  }

  // The body expressions are the expr children after the signature.
  final bodyExprs = <Expr>[];
  for (final c in children.skip(1)) {
    bodyExprs.add(extractExpr(c, depth + 1));
  }
  if (bodyExprs.isEmpty) {
    throw TwigParseError(
        message: '(define ...) must have a body expression',
        line: line,
        column: column);
  }

  final hasParen = sigNode.children.any((c) => _isTokenNamed(c, 'LPAREN'));

  if (!hasParen) {
    // Value-define: (define name expr) or (define name : Type expr).
    if (bodyExprs.length != 1) {
      throw TwigParseError(
          message: '(define name expr) takes exactly one body '
              'expression — use (define (name args...) body+) for '
              'multi-expression bodies',
          line: line,
          column: column);
    }
    final nameTok = _firstTokenNamed(sigNode, 'NAME');
    if (nameTok == null) {
      throw TwigParseError(
          message: '(define ...) missing a name', line: line, column: column);
    }

    // Check for an optional `: type_annotation` sub-node.
    TypeAnnotation? typeAnnotation;
    for (final c in sigNode.children) {
      if (c is ASTNode && c.ruleName == 'type_annotation') {
        typeAnnotation = extractTypeAnnotation(c);
        break;
      }
    }

    return Define(
        name: nameTok.value,
        typeAnnotation: typeAnnotation,
        expr: bodyExprs.single,
        line: line,
        column: column);
  }

  // Function-sugar: (define (name typed_param...) body+).
  final sig = extractFnSignature(sigNode);

  // Source position from the first NAME token (the fn name). The
  // reference unwraps here; equally safe: extractFnSignature above
  // succeeded, and it scans the same children for the same NAME
  // predicate, so a NAME token provably exists.
  final nameTok = _firstTokenNamed(sigNode, 'NAME')!;

  final lam = Lambda(
      params: sig.params,
      paramAnnotations: sig.paramAnnotations,
      returnAnnotation: sig.returnAnnotation,
      body: bodyExprs,
      line: nameTok.line,
      column: nameTok.column);
  return Define(
      name: sig.fnName,
      // Function defines carry the annotation inside the Lambda.
      typeAnnotation: null,
      expr: lam,
      line: line,
      column: column);
}

/// The parsed pieces of a function signature: name, params,
/// per-param annotations, and the return annotation.
typedef FnSignature = ({
  String fnName,
  List<String> params,
  List<TypeAnnotation?> paramAnnotations,
  TypeAnnotation? returnAnnotation,
});

/// Walk the children of a `name_or_signature` node with a leading
/// LPAREN (the function-definition sugar form).
///
/// Child structure:
/// `LPAREN NAME { typed_param } [ ARROW type_annotation ] RPAREN`.
/// `->` is a dedicated ARROW token (not a NAME), so the
/// `{ typed_param }` repetition cannot consume it.
FnSignature extractFnSignature(ASTNode sigNode) {
  final (line, column) = _pos(sigNode);

  String? fnName;
  final params = <String>[];
  final paramAnnotations = <TypeAnnotation?>[];
  TypeAnnotation? returnAnnotation;

  final children = sigNode.children;
  final n = children.length;
  var i = 0;

  while (i < n) {
    final child = children[i];
    if (child is Token) {
      switch (child.type) {
        case 'LPAREN':
        case 'RPAREN':
          i++; // punctuation — skip
        case 'ARROW':
          // The next sibling must be a `type_annotation` sub-node.
          i++;
          if (i < n &&
              children[i] is ASTNode &&
              (children[i] as ASTNode).ruleName == 'type_annotation') {
            returnAnnotation = extractTypeAnnotation(children[i] as ASTNode);
            i++;
            continue;
          }
          throw TwigParseError(
              message: "'->' in function signature must be followed "
                  'by a type annotation',
              line: child.line,
              column: child.column);
        case 'NAME':
          if (fnName == null) {
            // First NAME after the opening LPAREN → function name.
            fnName = child.value;
            i++;
          } else {
            // A bare NAME parameter (unannotated).
            params.add(child.value);
            paramAnnotations.add(null);
            i++;
          }
        default:
          // The KEYWORD "define" may leak through, among other
          // punctuation — skip anything else.
          i++;
      }
    } else if (child is ASTNode) {
      switch (child.ruleName) {
        case 'typed_param':
          final (paramName, ann) = extractTypedParam(child);
          params.add(paramName);
          paramAnnotations.add(ann);
          i++;
        default:
          // A standalone type_annotation without a preceding ARROW,
          // or anything else unexpected: skip, staying robust
          // against future grammar extensions.
          i++;
      }
    } else {
      i++;
    }
  }

  final name = fnName;
  if (name == null) {
    throw TwigParseError(
        message: '(define ...) missing function name in signature',
        line: line,
        column: column);
  }
  return (
    fnName: name,
    params: params,
    paramAnnotations: paramAnnotations,
    returnAnnotation: returnAnnotation
  );
}

/// Extract one `typed_param` grammar node: either bare `NAME`
/// (returns `(name, null)`) or `(NAME COLON type_annotation)`.
(String, TypeAnnotation?) extractTypedParam(ASTNode node) {
  final (line, column) = _pos(node);
  final nameTok = _firstTokenNamed(node, 'NAME');
  if (nameTok == null) {
    throw TwigParseError(
        message: 'typed_param: missing parameter name',
        line: line,
        column: column);
  }
  TypeAnnotation? ann;
  for (final c in node.children) {
    if (c is ASTNode && c.ruleName == 'type_annotation') {
      ann = extractTypeAnnotation(c);
      break;
    }
  }
  return (nameTok.value, ann);
}

/// Extract a `match_form` node: `(match expr { match_arm })`.
Match extractMatch(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  _checkDepth(depth, line, column);

  final children = _astChildren(node);
  ASTNode? scrutineeNode;
  for (final c in children) {
    if (c.ruleName == 'expr') {
      scrutineeNode = c;
      break;
    }
  }
  if (scrutineeNode == null) {
    throw TwigParseError(
        message: '(match ...) missing scrutinee expression',
        line: line,
        column: column);
  }
  final scrutinee = extractExpr(scrutineeNode, depth + 1);

  final arms = <MatchArm>[];
  for (final child in children) {
    if (child.ruleName == 'match_arm') {
      arms.add(extractMatchArm(child, depth + 1));
    }
  }

  if (arms.isEmpty) {
    throw TwigParseError(
        message: '(match ...) needs at least one arm',
        line: line,
        column: column);
  }

  return Match(scrutinee: scrutinee, arms: arms, line: line, column: column);
}

/// Extract a `match_arm` node: `(match_pat expr { expr })`.
MatchArm extractMatchArm(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  _checkDepth(depth, line, column);

  final children = _astChildren(node);

  ASTNode? patNode;
  for (final c in children) {
    if (c.ruleName == 'match_pat') {
      patNode = c;
      break;
    }
  }
  if (patNode == null) {
    throw TwigParseError(
        message: 'match arm missing pattern', line: line, column: column);
  }
  final pat = extractMatchPat(patNode);

  final body = <Expr>[];
  for (final c in children) {
    if (c.ruleName == 'expr') {
      body.add(extractExpr(c, depth + 1));
    }
  }

  if (body.isEmpty) {
    throw TwigParseError(
        message: 'match arm missing body expression',
        line: line,
        column: column);
  }

  return MatchArm(pat: pat, body: body);
}

/// Extract a `match_pat` node: `LPAREN NAME { NAME } RPAREN | NAME`.
MatchPat extractMatchPat(ASTNode node) {
  final (line, column) = _pos(node);
  final hasParen = node.children.any((c) => _isTokenNamed(c, 'LPAREN'));

  if (!hasParen) {
    // Bare NAME — wildcard or binding.
    final nameTok = _firstTokenNamed(node, 'NAME');
    if (nameTok == null) {
      throw TwigParseError(
          message: 'match_pat: expected NAME', line: line, column: column);
    }
    if (nameTok.value == '_') return const WildcardPat();
    return BindingPat(nameTok.value);
  }

  // Parenthesised — variant pattern: (VariantName b1 b2 ...).
  final nameToks = _tokensNamed(node, 'NAME');
  if (nameToks.isEmpty) {
    throw TwigParseError(
        message: 'match_pat: variant pattern missing constructor name',
        line: line,
        column: column);
  }
  final variantName = nameToks.first.value;
  final bindings = [for (final t in nameToks.skip(1)) t.value];
  return VariantPat(name: variantName, bindings: bindings);
}

/// Extract one `expr` node: atom | quoted | compound.
Expr extractExpr(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  _checkDepth(depth, line, column);
  if (node.ruleName != 'expr') {
    throw TwigParseError(
        message: "expected 'expr', got \"${node.ruleName}\"",
        line: line,
        column: column);
  }
  final kids = _astChildren(node);
  if (kids.isEmpty) {
    throw TwigParseError(
        message: 'empty expr node', line: line, column: column);
  }
  final inner = kids.first;
  switch (inner.ruleName) {
    case 'atom':
      return extractAtom(inner);
    case 'quoted':
      return extractQuoted(inner);
    case 'compound':
      return extractCompound(inner, depth + 1);
    default:
      throw TwigParseError(
          message: "unexpected expr child: \"${inner.ruleName}\"",
          line: line,
          column: column);
  }
}

/// Extract one `atom` node: INTEGER | BOOL_TRUE | BOOL_FALSE |
/// "nil" | NAME | STRING.
///
/// String literals arrive fully decoded (the lexer's escape pass
/// stripped the quotes and decoded sequences before the token
/// reached the parser), so the value is used directly.
Expr extractAtom(ASTNode node) {
  final (line, column) = _pos(node);
  Token? tok;
  for (final c in node.children) {
    if (c is Token) {
      tok = c;
      break;
    }
  }
  if (tok == null) {
    throw TwigParseError(message: 'empty atom', line: line, column: column);
  }
  final t = tok;
  switch (t.type) {
    case 'INTEGER':
      final v = _parseI64(t.value);
      if (v == null) {
        throw TwigParseError(
            message: 'integer literal "${t.value}" does not fit in i64',
            line: t.line,
            column: t.column);
      }
      return IntLit(value: v, line: t.line, column: t.column);
    case 'BOOL_TRUE':
      return BoolLit(value: true, line: t.line, column: t.column);
    case 'BOOL_FALSE':
      return BoolLit(value: false, line: t.line, column: t.column);
    case 'KEYWORD':
      if (t.value == 'nil') {
        return NilLit(line: t.line, column: t.column);
      }
      throw TwigParseError(
          message: 'unexpected atom token: type="KEYWORD" value="${t.value}"',
          line: t.line,
          column: t.column);
    case 'NAME':
      return VarRef(name: t.value, line: t.line, column: t.column);
    case 'STRING':
      return StrLit(value: t.value, line: t.line, column: t.column);
    default:
      throw TwigParseError(
          message: 'unexpected atom token: type="${t.type}" value="${t.value}"',
          line: t.line,
          column: t.column);
  }
}

/// Extract one `quoted` node (`QUOTE NAME`) into a [SymLit].
Expr extractQuoted(ASTNode node) {
  final (line, column) = _pos(node);
  final nameTok = _firstTokenNamed(node, 'NAME');
  if (nameTok == null) {
    throw TwigParseError(
        message: "expected NAME after '", line: line, column: column);
  }
  return SymLit(name: nameTok.value, line: line, column: column);
}

/// Extract one `compound` node by dispatching on its inner form.
Expr extractCompound(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  _checkDepth(depth, line, column);
  final kids = _astChildren(node);
  if (kids.isEmpty) {
    throw TwigParseError(
        message: 'empty compound node', line: line, column: column);
  }
  final inner = kids.first;
  switch (inner.ruleName) {
    case 'if_form':
      return extractIf(inner, depth + 1);
    case 'let_form':
      return extractLet(inner, depth + 1);
    case 'let_star_form':
      return extractLetStar(inner, depth + 1);
    case 'begin_form':
      return extractBegin(inner, depth + 1);
    case 'lambda_form':
      return extractLambda(inner, depth + 1);
    case 'quote_form':
      return extractQuoteForm(inner);
    case 'match_form':
      return extractMatch(inner, depth + 1);
    case 'apply':
      return extractApply(inner, depth + 1);
    default:
      throw TwigParseError(
          message: "unexpected compound child: \"${inner.ruleName}\"",
          line: line,
          column: column);
  }
}

/// Extract one `if_form` node: exactly 3 `expr` children.
If extractIf(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  final exprs = <Expr>[];
  for (final c in _astChildren(node)) {
    if (c.ruleName == 'expr') {
      exprs.add(extractExpr(c, depth + 1));
    }
  }
  if (exprs.length != 3) {
    throw TwigParseError(
        message: '(if ...) takes exactly 3 expressions',
        line: line,
        column: column);
  }
  return If(
      cond: exprs[0],
      thenBranch: exprs[1],
      elseBranch: exprs[2],
      line: line,
      column: column);
}

/// Extract one `let_form` node.
Let extractLet(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  final bindings = <(String, Expr)>[];
  final body = <Expr>[];
  for (final child in _astChildren(node)) {
    switch (child.ruleName) {
      case 'binding':
        bindings.add(extractBinding(child, depth + 1));
      case 'expr':
        body.add(extractExpr(child, depth + 1));
      default:
        break;
    }
  }
  if (body.isEmpty) {
    throw TwigParseError(
        message: '(let (...) ...) needs at least one body expression',
        line: line,
        column: column);
  }
  return Let(bindings: bindings, body: body, line: line, column: column);
}

/// Extract one `let_star_form` node.
///
/// Identical shape to [extractLet] — the semantic difference
/// (sequential vs. parallel binding) is handled by the IR compiler,
/// not the extractor.
LetStar extractLetStar(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  final bindings = <(String, Expr)>[];
  final body = <Expr>[];
  for (final child in _astChildren(node)) {
    switch (child.ruleName) {
      case 'binding':
        bindings.add(extractBinding(child, depth + 1));
      case 'expr':
        body.add(extractExpr(child, depth + 1));
      default:
        break;
    }
  }
  if (body.isEmpty) {
    throw TwigParseError(
        message: '(let* (...) ...) needs at least one body expression',
        line: line,
        column: column);
  }
  return LetStar(bindings: bindings, body: body, line: line, column: column);
}

/// Extract one `binding` node: `(NAME expr)`.
(String, Expr) extractBinding(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  final nameTok = _firstTokenNamed(node, 'NAME');
  if (nameTok == null) {
    throw TwigParseError(
        message: 'malformed binding — expected (name expr)',
        line: line,
        column: column);
  }
  Expr? expr;
  for (final c in _astChildren(node)) {
    if (c.ruleName == 'expr') {
      expr = extractExpr(c, depth + 1);
      break;
    }
  }
  if (expr == null) {
    throw TwigParseError(
        message: 'malformed binding — missing expression',
        line: line,
        column: column);
  }
  return (nameTok.value, expr);
}

/// Extract one `begin_form` node: one or more `expr` children.
Begin extractBegin(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  final exprs = <Expr>[];
  for (final c in _astChildren(node)) {
    if (c.ruleName == 'expr') {
      exprs.add(extractExpr(c, depth + 1));
    }
  }
  if (exprs.isEmpty) {
    throw TwigParseError(
        message: '(begin ...) needs at least one expression',
        line: line,
        column: column);
  }
  return Begin(exprs: exprs, line: line, column: column);
}

/// Extract one `lambda_form` node.
///
/// Walks children left-to-right: collect NAMEs (params) before the
/// first nested `expr`, then collect `expr`s as body. Anonymous
/// lambdas support no type annotations in the v1 grammar, so
/// `paramAnnotations` is all null and `returnAnnotation` is null.
Lambda extractLambda(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  final params = <String>[];
  final body = <Expr>[];
  var seenFirstExpr = false;
  for (final child in node.children) {
    if (child is ASTNode && child.ruleName == 'expr') {
      body.add(extractExpr(child, depth + 1));
      seenFirstExpr = true;
    } else if (child is Token && !seenFirstExpr && child.type == 'NAME') {
      params.add(child.value);
    }
  }
  if (body.isEmpty) {
    throw TwigParseError(
        message: '(lambda (...) ...) needs at least one body expression',
        line: line,
        column: column);
  }
  return Lambda(
      params: params,
      paramAnnotations: [for (var i = 0; i < params.length; i++) null],
      returnAnnotation: null,
      body: body,
      line: line,
      column: column);
}

/// Extract one `quote_form` node (`(quote NAME)`) into a [SymLit].
SymLit extractQuoteForm(ASTNode node) {
  final (line, column) = _pos(node);
  final nameTok = _firstTokenNamed(node, 'NAME');
  if (nameTok == null) {
    throw TwigParseError(
        message: '(quote ...) needs a name', line: line, column: column);
  }
  return SymLit(name: nameTok.value, line: line, column: column);
}

/// Extract one `apply` node: the first `expr` child is the function,
/// the rest are arguments.
Apply extractApply(ASTNode node, int depth) {
  final (line, column) = _pos(node);
  final exprs = <Expr>[];
  for (final c in _astChildren(node)) {
    if (c.ruleName == 'expr') {
      exprs.add(extractExpr(c, depth + 1));
    }
  }
  if (exprs.isEmpty) {
    throw TwigParseError(
        message: "empty application '()' — use 'nil' for the empty list",
        line: line,
        column: column);
  }
  return Apply(
      fnExpr: exprs.first,
      args: exprs.skip(1).toList(),
      line: line,
      column: column);
}

// String escape sequences are decoded by the lexer's escape pass
// BEFORE the token reaches the parser (which also strips the
// surrounding quotes), so `extractAtom` uses the STRING value
// directly with no second decode pass. Unknown sequences pass
// through as just the char (lexer-layer behavior).
