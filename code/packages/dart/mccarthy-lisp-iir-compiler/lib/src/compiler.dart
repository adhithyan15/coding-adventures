/// McCarthy 1960 Lisp → IIR lowering.
///
/// The Dart lane of the Rust `mccarthy-lisp-iir-compiler` crate: walks
/// the generic CST from `parseMcCarthyToCst` (never the typed AST —
/// LANG84) and lowers McCarthy programs into an [IIRModule] for
/// `mccarthy-lisp-vm`.
library;

import 'dart:collection';

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_mccarthy_lisp_parser/mccarthy_lisp_parser.dart';
import 'package:coding_adventures_parser/parser.dart';

/// IIR type-hint string for the nil / cons reference type.
const String refPair = 'ref<LispyPair>';

/// The reserved tag symbol at the head of every closure value
/// `(*CLOSURE* fn-name . env)`. Must stay in sync with the same
/// constant in `mccarthy-lisp-vm`. Un-lexable source (a symbol is
/// `[A-Z][A-Z0-9-]*`), so no user program can forge a closure.
const String closureTag = '*CLOSURE*';

final BigInt _bigI64Min = BigInt.from(-9223372036854775808);
final BigInt _bigI64Max = BigInt.from(9223372036854775807);

/// A failure to compile a McCarthy Lisp program to IIR.
///
/// Thrown (rather than returned) following the lane convention for
/// the reference's `Result<_, CompileError>`. Wraps a parser
/// failure (malformed source, reported as `parse: …`) or a
/// lowering failure (an unsupported form or unbound symbol).
class CompileError implements Exception {
  const CompileError(this.message);

  /// Human-readable explanation.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is CompileError && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'McCarthy compile error: $message';
}

/// Compile McCarthy Lisp source text into an [IIRModule].
///
/// Tokenises and parses via `parseMcCarthyToCst` (the
/// grammar-driven lexer + parser, with their DoS guards), then
/// hands the resulting parse tree to [compileAst].
IIRModule compileSource(String source, String moduleName) {
  final ASTNode tree;
  try {
    tree = parseMcCarthyToCst(source);
  } on McCarthyParseError catch (e) {
    throw CompileError('parse: $e');
  }
  return compileAst(tree, moduleName);
}

/// Lower a McCarthy Lisp parse tree into an [IIRModule].
///
/// `tree` must be the `program` root that `parseMcCarthyToCst`
/// returns. The tree is first validated by [_checkCst] (integer
/// range, nesting depth, rule shapes), then walked directly.
///
/// No emitted-IIR validation check: the emitter only produces
/// well-formed modules (every `call` target exists, every branch
/// target is defined), so the reference's internal-error arm is
/// unreachable — it exists to catch emitter bugs, which the
/// corpus-wide validation edge test guards instead.
IIRModule compileAst(ASTNode tree, String moduleName) {
  try {
    _checkCst(tree);
  } on McCarthyParseError catch (e) {
    throw CompileError('parse: $e');
  }
  // After `_checkCst`, every node child of `program` is a `sexpr`.
  final forms = _nodeChildren(tree).map(Sx.node).toList();

  final c = _Compiler();
  c.lowerProgram(forms);

  final main = IIRFunction(
      name: 'main', params: [], returnType: 'ref<any>', instructions: c.instrs);
  main.registerCount = c.tmp;

  final module = IIRModule(name: moduleName, language: 'mccarthy-lisp');
  // The `LAMBDA` functions first, then the `main` entry point.
  module.functions.addAll(c.functions);
  module.functions.add(main);
  module.entryPoint = 'main';
  return module;
}

/// The nested-node children of [node], skipping bare tokens (`(`,
/// `)`, `'`, `.`).
Iterable<ASTNode> _nodeChildren(ASTNode node) =>
    node.children.whereType<ASTNode>();

/// The first nested-node child of [node], if any.
ASTNode? _firstNode(ASTNode node) {
  for (final child in node.children) {
    if (child is ASTNode) {
      return child;
    }
  }
  return null;
}

/// A borrowed handle on one S-expression *position* in the parse
/// tree.
///
/// Almost always this is a `sexpr` node. The one exception is the
/// `QUOTE` symbol that the `'` sugar abbreviates: `'X` means
/// `(QUOTE X)`, but the CST has no `SYMBOL "QUOTE"` token to point
/// at — only the `'` punctuation — so that first element is
/// represented by [SxQuoteSymbol].
sealed class Sx {
  const Sx();

  /// A `sexpr` node (whose single child is an `atom`, `list` or
  /// `quoted` node).
  factory Sx.node(ASTNode node) = SxNode;

  /// The implicit symbol `QUOTE` at the head of a `quoted` node's
  /// two-cell list.
  factory Sx.quoteSymbol() = SxQuoteSymbol;
}

final class SxNode extends Sx {
  const SxNode(this.node);
  final ASTNode node;
}

final class SxQuoteSymbol extends Sx {
  const SxQuoteSymbol();
}

/// What an S-expression *is*, in McCarthy's four-way reading — the
/// one question the lowering ever asks of a node.
sealed class Shape {
  const Shape();
}

/// `()` — the empty list.
final class ShapeNil extends Shape {
  const ShapeNil();
}

/// A `SYMBOL` token's text (or the implicit `QUOTE`).
final class ShapeSymbol extends Shape {
  const ShapeSymbol(this.name);
  final String name;
}

/// An `INTEGER` token's text ([_checkCst] has already proved it
/// fits in `i64`; [_decodeInt] turns it into the value).
final class ShapeInt extends Shape {
  const ShapeInt(this.text);
  final String text;
}

/// A cons cell, as a cursor into the tree.
final class ShapePair extends Shape {
  const ShapePair(this.cell);
  final Cell cell;
}

/// A cons cell, located *inside* the parse tree.
///
/// McCarthy's `(A B C)` is the cons chain `(A . (B . (C . NIL)))`.
/// The CST stores it flat — one `list_body` node with three `sexpr`
/// children — so a cell is simply "the `list_body`, starting at
/// child `at`". A `quoted` node `'X` stands for the two-cell list
/// `(QUOTE X)`.
sealed class Cell {
  const Cell();
}

/// The cell whose `car` is child `at` (a `sexpr` node) of `body`.
final class CellBody extends Cell {
  const CellBody({required this.body, required this.at});

  /// The `list_body` node.
  final ASTNode body;

  /// Index into `body.children` of this cell's `car`.
  final int at;
}

/// One of the two cells of a `quoted` node, whose quoted `sexpr` is
/// `datum` (`second == false` is the `(QUOTE …)` cell).
final class CellQuote extends Cell {
  const CellQuote({required this.datum, required this.second});

  /// The `sexpr` after the `'`.
  final ASTNode datum;

  /// `false` = the `(QUOTE …)` cell, `true` = the `(X)` cell.
  final bool second;
}

extension SxShape on Sx {
  /// Classify this position. Looks at the `sexpr` node's single
  /// child (and, for an atom, at its token's *type*, never its
  /// spelling).
  ///
  /// Every tree reaching here has passed [_checkCst], which
  /// guarantees the shapes below: a `sexpr` always has its inner
  /// node, an `atom` always holds a `SYMBOL` or `INTEGER` token,
  /// and the inner rule is always `atom`/`list`/`quoted` (a `list`
  /// may still lack its body node — `()` with no body at all reads
  /// as Nil). The reference keeps `Nil` fallbacks so
  /// classification is total and never throws; here the
  /// post-check guarantees justify the direct structure instead.
  Shape get shape {
    final self = this;
    if (self is SxQuoteSymbol) {
      return const ShapeSymbol('QUOTE');
    }
    final sexpr = (self as SxNode).node;
    final inner = _firstNode(sexpr)!;
    if (inner.ruleName == 'atom') {
      Token? tok;
      for (final child in inner.children) {
        if (child is Token) {
          tok = child;
          break;
        }
      }
      // Post-check, the token exists and is SYMBOL or INTEGER.
      if (tok!.type == 'SYMBOL') {
        return ShapeSymbol(tok.value);
      }
      return ShapeInt(tok.value);
    }
    if (inner.ruleName == 'list') {
      final body = _firstNode(inner);
      if (body == null) {
        return const ShapeNil();
      }
      return spineAt(body, 0);
    }
    // Post-check, only `quoted` remains.
    final datum = _firstNode(inner)!;
    return ShapePair(CellQuote(datum: datum, second: false));
  }
}

/// The shape of the list that starts at child `from` of a
/// `list_body`.
///
/// Scans forward to the next interesting child: a `sexpr` node is
/// a cell whose `car` is that node; a `DOT` token is the explicit
/// tail (the shape of the last `sexpr` after the dot — the
/// grammar allows only one); the end is `Nil`.
Shape spineAt(ASTNode body, int from) {
  final kids = body.children;
  for (var i = from; i < kids.length; i++) {
    final child = kids[i];
    if (child is Token && child.type == 'DOT') {
      ASTNode? tail;
      for (var j = kids.length - 1; j > i; j--) {
        final c = kids[j];
        if (c is ASTNode && c.ruleName == 'sexpr') {
          tail = c;
          break;
        }
      }
      if (tail == null) {
        return const ShapeNil();
      }
      return Sx.node(tail).shape;
    }
    if (child is ASTNode && child.ruleName == 'sexpr') {
      return ShapePair(CellBody(body: body, at: i));
    }
  }
  return const ShapeNil();
}

extension CellHalves on Cell {
  /// The first half of the cell.
  Sx get car {
    final self = this;
    if (self is CellBody) {
      // `at` always indexes a `sexpr` node (see [spineAt], the only
      // `CellBody` constructor site): the cast cannot fail.
      return Sx.node(self.body.children[self.at] as ASTNode);
    }
    final quote = self as CellQuote;
    if (!quote.second) {
      return Sx.quoteSymbol();
    }
    return Sx.node(quote.datum);
  }

  /// The rest of the list after this cell.
  Shape get cdr {
    final self = this;
    if (self is CellBody) {
      return spineAt(self.body, self.at + 1);
    }
    final quote = self as CellQuote;
    if (!quote.second) {
      return ShapePair(CellQuote(datum: quote.datum, second: true));
    }
    return const ShapeNil();
  }
}

/// Decode an `INTEGER` token's text. [_checkCst] has already
/// proved every `INTEGER` token in the tree fits in `i64`, so the
/// failure arm is unreachable (the reference keeps it as a
/// defensive `Result`; here the post-check guarantee justifies the
/// direct unwrap).
int _decodeInt(String text) => _tryParseI64(text)!;

/// Parse like Rust's `i64::from_str`: an optional single sign and
/// ASCII digits only (Dart's `int.tryParse` is looser about
/// whitespace, so a shape guard keeps hand-built trees honest).
int? _tryParseI64(String text) {
  if (!RegExp(r'^[+-]?[0-9]+$').hasMatch(text)) {
    return null;
  }
  final v = BigInt.parse(text.startsWith('+') ? text.substring(1) : text);
  if (v < _bigI64Min || v > _bigI64Max) {
    return null;
  }
  return v.toInt();
}

// ---------------------------------------------------------------------------
// CST validation (one pass, before lowering)
// ---------------------------------------------------------------------------

/// Check that `root` is a well-formed McCarthy `program` tree: the
/// root must be `program`; every expression node a `sexpr` with an
/// `atom`/`list`/`quoted` child; every `INTEGER` fitting in `i64`;
/// nesting within [maxAstDepth]. Left-to-right, depth-first, so the
/// first problem in the source is the one reported.
void _checkCst(ASTNode root) {
  if (root.ruleName != 'program') {
    final pos = _pos(root);
    throw McCarthyParseError(
        message: 'expected \'program\' root, got "${root.ruleName}"',
        line: pos.$1,
        column: pos.$2);
  }
  for (final form in _nodeChildren(root)) {
    _checkSexpr(form, 0);
  }
}

/// Best-effort source position of a CST node (falls back to 1:1).
(int, int) _pos(ASTNode node) => (node.startLine ?? 1, node.startColumn ?? 1);

/// Refuse to go deeper than [maxAstDepth].
void _checkDepth(int depth, ASTNode node) {
  if (depth > maxAstDepth) {
    final pos = _pos(node);
    throw McCarthyParseError(
        message: 'AST nesting exceeds MAX_AST_DEPTH ($maxAstDepth) \u2014 '
            'refusing to recurse further to avoid stack overflow',
        line: pos.$1,
        column: pos.$2);
  }
}

/// `sexpr = atom | list | quoted`.
void _checkSexpr(ASTNode node, int depth) {
  _checkDepth(depth, node);
  final pos = _pos(node);
  if (node.ruleName != 'sexpr') {
    throw McCarthyParseError(
        message: 'expected \'sexpr\', got "${node.ruleName}"',
        line: pos.$1,
        column: pos.$2);
  }
  final inner = _firstNode(node);
  if (inner == null) {
    throw McCarthyParseError(
        message: 'empty sexpr node', line: pos.$1, column: pos.$2);
  }
  switch (inner.ruleName) {
    case 'atom':
      _checkAtom(inner);
    case 'list':
      _checkList(inner, depth + 1);
    case 'quoted':
      _checkQuoted(inner, depth + 1);
    default:
      throw McCarthyParseError(
          message: 'unexpected sexpr child: "${inner.ruleName}"',
          line: pos.$1,
          column: pos.$2);
  }
}

/// `atom = SYMBOL | INTEGER`; an `INTEGER` must fit in `i64`.
void _checkAtom(ASTNode node) {
  final pos = _pos(node);
  Token? tok;
  for (final child in node.children) {
    if (child is Token) {
      tok = child;
      break;
    }
  }
  if (tok == null) {
    throw McCarthyParseError(
        message: 'empty atom node', line: pos.$1, column: pos.$2);
  }
  switch (tok.type) {
    // Re-check the lexer's `SYMBOL = /[A-Z][A-Z0-9-]*/` shape.
    // Source text can never break it, but `compileAst` is public
    // and a hand-built tree could carry any text in a SYMBOL token.
    case 'SYMBOL' when _isLexerSymbol(tok.value):
      return;
    case 'SYMBOL':
      throw McCarthyParseError(
          message: 'symbol "${tok.value}" is not a McCarthy Lisp symbol',
          line: tok.line,
          column: tok.column);
    case 'INTEGER':
      if (_tryParseI64(tok.value) == null) {
        throw McCarthyParseError(
            message: 'integer literal "${tok.value}" does not fit in i64',
            line: tok.line,
            column: tok.column);
      }
    default:
      throw McCarthyParseError(
          message:
              'unexpected atom token: type="${tok.type}" value="${tok.value}"',
          line: tok.line,
          column: tok.column);
  }
}

/// Does `text` match `mccarthy_lisp.tokens`'
/// `SYMBOL = /[A-Z][A-Z0-9-]*/`?
bool _isLexerSymbol(String text) {
  if (text.isEmpty) {
    return false;
  }
  final units = text.codeUnits;
  if (units[0] < 0x41 || units[0] > 0x5A) {
    return false;
  }
  for (var i = 1; i < units.length; i++) {
    final c = units[i];
    final ok =
        (c >= 0x41 && c <= 0x5A) || (c >= 0x30 && c <= 0x39) || c == 0x2D;
    if (!ok) {
      return false;
    }
  }
  return true;
}

/// `list = LPAREN list_body RPAREN` — check every `sexpr` in the
/// body. Like [spineAt], only `sexpr` nodes matter.
void _checkList(ASTNode node, int depth) {
  _checkDepth(depth, node);
  final body = _firstNode(node);
  if (body == null) {
    return;
  }
  for (final child in _nodeChildren(body)) {
    if (child.ruleName == 'sexpr') {
      _checkSexpr(child, depth + 1);
    }
  }
}

/// `quoted = QUOTE sexpr` — the `'` must be followed by an
/// expression.
void _checkQuoted(ASTNode node, int depth) {
  _checkDepth(depth, node);
  final pos = _pos(node);
  final inner = _firstNode(node);
  if (inner == null) {
    throw McCarthyParseError(
        message: "expected an expression after '",
        line: pos.$1,
        column: pos.$2);
  }
  _checkSexpr(inner, depth + 1);
}

// ---------------------------------------------------------------------------
// Compiler
// ---------------------------------------------------------------------------

/// Accumulates the instruction stream of the function currently
/// being lowered (the top-level `main` body, or — temporarily,
/// while lowering a `LAMBDA` — that lambda's body).
class _Compiler {
  /// Instructions of the function under construction.
  List<IIRInstr> instrs = [];

  /// Completed `LAMBDA` functions, to be added to the module
  /// alongside `main`.
  final List<IIRFunction> functions = [];

  /// Monotonic counter for fresh SSA temp names (`v0`, `v1`, …).
  int tmp = 0;

  /// Monotonic counter for fresh, unique branch-label names.
  int label = 0;

  /// Monotonic counter for gensym `LAMBDA` function names.
  int fnCtr = 0;

  /// The parameter names visible in the function currently being
  /// lowered.
  Set<String> params = {};

  /// `LABEL`-bound function names in lexical scope: source name →
  /// (internal IIR function name, declared parameter count,
  /// captured free-variable names).
  final Map<String, (String, int, List<String>)> functionsInScope = {};

  /// Allocate a fresh, never-reused temp register name.
  String fresh() {
    final name = 'v$tmp';
    tmp += 1;
    return name;
  }

  /// Allocate a fresh, never-reused label name (for `COND`
  /// branches).
  String freshLabel(String hint) {
    final name = 'L_${hint}_$label';
    label += 1;
    return name;
  }

  void emit(IIRInstr instr) {
    instrs.add(instr);
  }

  /// Lower the whole program: each top-level form in order, then a
  /// `ret` of the last form's value (or of `nil` for an empty
  /// program).
  void lowerProgram(List<Sx> forms) {
    String? last;
    for (final form in forms) {
      last = lowerExpr(form);
    }
    final result = last ?? emitNil();
    emit(IIRInstr(op: 'ret', srcs: [OpVar(result)], typeHint: 'ref<any>'));
  }

  /// Lower an expression in *value* position, returning the name of
  /// the register holding its runtime value.
  String lowerExpr(Sx expr) {
    final shape = expr.shape;
    if (shape is ShapeInt) {
      return emitInt(_decodeInt(shape.text));
    }
    if (shape is ShapeNil) {
      return emitNil();
    }
    if (shape is ShapeSymbol) {
      final name = shape.name;
      // A bare symbol resolves to a register read *only* if it is
      // a parameter of the function currently being lowered.
      if (params.contains(name)) {
        return name;
      }
      // A labelled function name used in *value* position is a
      // first-class recursive closure value.
      final binding = functionsInScope[name];
      if (binding != null) {
        return emitClosure(binding.$1, binding.$3);
      }
      throw CompileError('unbound variable `$name`: it is not a parameter in '
          'scope. (Lambdas don\'t capture free variables yet \u2014 closures '
          'are a later phase.) Did you mean to quote it as `\'$name`?');
    }
    // A pair in value position is an application (including a
    // `quoted` node, whose shape is the pair `QUOTE · (datum ·
    // NIL)`).
    return lowerApplication(shape as ShapePair);
  }

  /// Lower a `(head arg …)` application.
  String lowerApplication(ShapePair expr) {
    final items = _properList(expr);
    if (items == null) {
      throw CompileError(
          'improper list in call position (a dotted form like (A . B) is data, '
          'not a callable form \u2014 quote it)');
    }
    // Non-empty by construction: `_properList` of a `ShapePair`
    // always yields at least the head element (the reference's
    // empty-application arm is dead for the same reason — `()`
    // reads as `Nil`, never as a pair).
    final head = items.first;
    final args = items.sublist(1);

    // A `LAMBDA` form in head position is a *direct application*.
    if (_isLambdaForm(head)) {
      return lowerLambdaApplication(head, args);
    }
    // A `LABEL` form in head position is a *direct application* of
    // a named (recursive) lambda.
    if (_isLabelForm(head)) {
      return lowerLabelApplication(head, args);
    }

    final headShape = head.shape;
    if (headShape is ShapeSymbol) {
      final name = headShape.name;
      // A call whose head is a `LABEL`-bound name in scope is a
      // (possibly recursive) user-function call. Checked *before*
      // the parameter check and the primitive table so a labelled
      // name lexically shadows both.
      final binding = functionsInScope[name];
      if (binding != null) {
        if (args.length != binding.$2) {
          throw CompileError('function `$name` expects ${binding.$2} '
              'argument(s), got ${args.length}');
        }
        return lowerCallWithCaptures(binding.$1, binding.$3, args);
      }

      // A parameter in scope holds a runtime *value* (possibly a
      // closure): dynamic application. Checked before the primitive
      // table, so a parameter lexically shadows a primitive.
      if (params.contains(name)) {
        return lowerDynamicApply(head, args);
      }

      switch (name) {
        case 'QUOTE':
          final a = _expectArity(name, args, 1);
          return lowerQuote(a[0]);
        case 'CONS':
          final a = _expectArity(name, args, 2);
          final va = lowerExpr(a[0]);
          final vb = lowerExpr(a[1]);
          return emitBuiltin('cons', [va, vb], refPair);
        case 'CAR':
          final a = _expectArity(name, args, 1);
          final vx = lowerExpr(a[0]);
          return emitBuiltin('car', [vx], 'ref<any>');
        case 'CDR':
          final a = _expectArity(name, args, 1);
          final vx = lowerExpr(a[0]);
          return emitBuiltin('cdr', [vx], 'ref<any>');
        case 'ATOM':
          // (ATOM x) ≡ (not (pair? x))
          final a = _expectArity(name, args, 1);
          final vx = lowerExpr(a[0]);
          final isPair = emitBuiltin('pair?', [vx], 'bool');
          return emitBuiltin('not', [isPair], 'bool');
        case 'EQ':
          final a = _expectArity(name, args, 2);
          final va = lowerExpr(a[0]);
          final vb = lowerExpr(a[1]);
          return emitBuiltin('equal?', [va, vb], 'bool');
        case 'COND':
          return lowerCond(args);
        // A bare `LAMBDA` in value position is a closure value.
        case 'LAMBDA':
          return lowerLambdaValue(expr);
        // A bare `LABEL` in value position is a *recursive*
        // closure value.
        case 'LABEL':
          return lowerLabelValue(expr);
        default:
          throw CompileError('unknown form `$name`: supported forms are QUOTE, '
              'CONS, CAR, CDR, ATOM, EQ, COND, LAMBDA, and direct LAMBDA / LABEL '
              'application');
      }
    }
    // The head is itself an application: evaluate it and `apply`.
    if (headShape is ShapePair) {
      return lowerDynamicApply(head, args);
    }
    // Integers and the empty list are not callable.
    throw CompileError('cannot apply a ${_kindOf(headShape)} as a function '
        '(only a primitive, a LAMBDA/LABEL form, a parameter holding a '
        'closure, or an expression that returns one)');
  }

  /// Lower a direct lambda application
  /// `((LAMBDA (p1 … pn) body) a1 … an)`: lift the lambda, then
  /// emit a `call` forwarding the captured registers as leading
  /// arguments.
  String lowerLambdaApplication(Sx lambda, List<Sx> args) {
    final parts = _lambdaParts(lambda.shape);
    final params = parts.$1;
    final body = parts.$2;
    if (args.length != params.length) {
      throw CompileError('lambda expects ${params.length} argument(s), '
          'got ${args.length}');
    }
    final lifted = liftLambda(params, body);
    return lowerCallWithCaptures(lifted.$1, lifted.$2, args);
  }

  /// Lift a `(params, body)` lambda to a fresh top-level
  /// [`IIRFunction`] (gensym `lambda_<n>`) and return its name
  /// **and the captured free variables** (sorted).
  (String, List<String>) liftLambda(List<String> params, Sx body) {
    final own = params.toSet();
    final free = SplayTreeSet<String>();
    _collectFreeSymbols(body.shape, own, functionsInScope, free);
    final captured = free.where((s) => this.params.contains(s)).toList();

    final fnName = 'lambda_$fnCtr';
    fnCtr += 1;

    final scope = {...own, ...captured};
    final savedInstrs = instrs;
    instrs = [];
    final savedParams = this.params;
    this.params = scope;
    final bodyReg = lowerExpr(body);
    emit(IIRInstr(op: 'ret', srcs: [OpVar(bodyReg)], typeHint: 'ref<any>'));
    final bodyInstrs = instrs;
    instrs = savedInstrs;
    this.params = savedParams;

    // Parameter order: captured (sorted) first, then own.
    final paramPairs = <(String, String)>[
      for (final c in captured) (c, 'ref<any>'),
      for (final p in params) (p, 'ref<any>'),
    ];
    final f = IIRFunction(
        name: fnName,
        params: paramPairs,
        returnType: 'ref<any>',
        instructions: bodyInstrs);
    f.registerCount = tmp;
    functions.add(f);
    return (fnName, captured);
  }

  /// Emit `call fn_name [captured_regs…, arg_regs…]` for a direct
  /// application. The captured registers are read from the
  /// **caller's** scope and go first.
  String lowerCallWithCaptures(
      String fnName, List<String> captured, List<Sx> args) {
    final argRegs = <String>[];
    for (final a in args) {
      argRegs.add(lowerExpr(a));
    }
    final dest = fresh();
    final srcs = <Operand>[OpVar(fnName)];
    srcs.addAll(captured.map(OpVar.new));
    srcs.addAll(argRegs.map(OpVar.new));
    emit(IIRInstr(op: 'call', dest: dest, srcs: srcs, typeHint: 'ref<any>'));
    return dest;
  }

  /// Lower a `LAMBDA` in **value** position into a closure value
  /// `(*CLOSURE* fn-name . env)`.
  String lowerLambdaValue(ShapePair lambda) {
    final parts = _lambdaParts(lambda);
    final lifted = liftLambda(parts.$1, parts.$2);
    return emitClosure(lifted.$1, lifted.$2);
  }

  /// Materialise a closure value `(*CLOSURE* fn-name v1 … vk)` for
  /// the already-lifted `fnName` with captured values `v1…vk`.
  String emitClosure(String fnName, List<String> captured) {
    final tag = emitSymbol(closureTag);
    final fnsym = emitSymbol(fnName);
    // env = (v1 v2 … vk), built tail-first from the captured
    // registers.
    var env = emitNil();
    for (final c in captured.reversed) {
      env = emitBuiltin('cons', [c, env], refPair);
    }
    final inner = emitBuiltin('cons', [fnsym, env], refPair);
    return emitBuiltin('cons', [tag, inner], refPair);
  }

  /// Lower a *dynamic application*: evaluate the head to a register
  /// and emit `apply`. Arity is not known at compile time.
  String lowerDynamicApply(Sx head, List<Sx> args) {
    final fnReg = lowerExpr(head);
    final argRegs = <String>[];
    for (final a in args) {
      argRegs.add(lowerExpr(a));
    }
    final dest = fresh();
    final srcs = <Operand>[OpVar(fnReg)];
    srcs.addAll(argRegs.map(OpVar.new));
    emit(IIRInstr(op: 'apply', dest: dest, srcs: srcs, typeHint: 'ref<any>'));
    return dest;
  }

  /// Lift a `(LABEL name (LAMBDA (params) body))` to a fresh
  /// top-level [`IIRFunction`] (gensym `label_<n>`) and return its
  /// name + captured free variables (sorted). Like [liftLambda],
  /// but `name` is bound for recursion while the body lowers, and
  /// excluded from the captured set.
  (String, List<String>) liftLabel(String name, List<String> params, Sx body) {
    final bound = {...params, name};
    final free = SplayTreeSet<String>();
    _collectFreeSymbols(body.shape, bound, functionsInScope, free);
    final captured = free.where((s) => this.params.contains(s)).toList();

    final fnName = 'label_$fnCtr';
    fnCtr += 1;

    final scope = {...params, ...captured};
    final savedInstrs = instrs;
    instrs = [];
    final savedParams = this.params;
    this.params = scope;
    final shadowed = functionsInScope[name];
    functionsInScope[name] = (fnName, params.length, List.of(captured));

    final bodyReg = lowerExpr(body);
    emit(IIRInstr(op: 'ret', srcs: [OpVar(bodyReg)], typeHint: 'ref<any>'));

    final bodyInstrs = instrs;
    instrs = savedInstrs;
    this.params = savedParams;
    if (shadowed != null) {
      functionsInScope[name] = shadowed;
    } else {
      functionsInScope.remove(name);
    }

    final paramPairs = <(String, String)>[
      for (final c in captured) (c, 'ref<any>'),
      for (final p in params) (p, 'ref<any>'),
    ];
    final f = IIRFunction(
        name: fnName,
        params: paramPairs,
        returnType: 'ref<any>',
        instructions: bodyInstrs);
    f.registerCount = tmp;
    functions.add(f);
    return (fnName, captured);
  }

  /// Lower a direct application of a *named* lambda
  /// `((LABEL F (LAMBDA (p1 … pn) body)) a1 … an)`.
  String lowerLabelApplication(Sx label, List<Sx> args) {
    final labelParts = _labelParts(label.shape);
    final parts = _lambdaParts(labelParts.$2.shape);
    final params = parts.$1;
    final body = parts.$2;
    if (args.length != params.length) {
      throw CompileError(
          'labelled function `${labelParts.$1}` expects ${params.length} '
          'argument(s), got ${args.length}');
    }
    final lifted = liftLabel(labelParts.$1, params, body);
    return lowerCallWithCaptures(lifted.$1, lifted.$2, args);
  }

  /// Lower a `LABEL` in **value** position into a *recursive
  /// closure value*.
  String lowerLabelValue(ShapePair label) {
    final labelParts = _labelParts(label);
    final parts = _lambdaParts(labelParts.$2.shape);
    final lifted = liftLabel(labelParts.$1, parts.$1, parts.$2);
    return emitClosure(lifted.$1, lifted.$2);
  }

  /// Lower `(COND (p1 e1) (p2 e2) … (pn en))` into a chain of
  /// `jmp_if_false` + labels, funnelling every clause's value into
  /// one `result` register. No match → nil.
  String lowerCond(List<Sx> clauses) {
    final result = fresh();
    final endLabel = freshLabel('cond_end');

    for (final clause in clauses) {
      // Each clause is a proper list `(predicate expression)`.
      final parts = _properList(clause.shape);
      if (parts == null) {
        throw CompileError(
            'a COND clause must be a list `(predicate expression)`');
      }
      if (parts.length != 2) {
        throw CompileError('a COND clause must be `(predicate expression)` '
            '\u2014 2 elements, got ${parts.length}');
      }
      final predicate = parts[0];
      final expression = parts[1];

      final nextLabel = freshLabel('cond_next');
      final vp = lowerExpr(predicate);
      emitJmpIfFalse(vp, nextLabel);
      final ve = lowerExpr(expression);
      emitMov(result, ve);
      emitJmp(endLabel);
      emitLabel(nextLabel);
    }

    // Fell past every clause → nil.
    final nil = emitNil();
    emitMov(result, nil);
    emitLabel(endLabel);
    return result;
  }

  /// Materialise a quoted datum as runtime values. Unlike
  /// [lowerExpr], a symbol here is *data*, not a variable
  /// reference, and a pair is a literal cons, not a call.
  ///
  /// The cdr-spine is walked iteratively (a flat quoted list has
  /// paren-depth 1, so it sails past the parser's nesting cap — a
  /// recursive walk would overflow the stack on large N).
  String lowerQuote(Sx datum) {
    final cars = <String>[];
    var cur = datum.shape;
    late final String tail;
    while (true) {
      if (cur is ShapePair) {
        // car-nesting is bounded by paren depth.
        cars.add(lowerQuote(cur.cell.car));
        cur = cur.cell.cdr;
      } else if (cur is ShapeInt) {
        tail = emitInt(_decodeInt(cur.text));
        break;
      } else if (cur is ShapeNil) {
        tail = emitNil();
        break;
      } else {
        tail = emitSymbol((cur as ShapeSymbol).name);
        break;
      }
    }
    // Fold: cons(car_0, cons(car_1, … cons(car_{k-1}, tail))).
    var acc = tail;
    for (final car in cars.reversed) {
      acc = emitBuiltin('cons', [car, acc], refPair);
    }
    return acc;
  }

  /// `const v, Int(n) : i64`
  String emitInt(int n) {
    final v = fresh();
    emit(IIRInstr(op: 'const', dest: v, srcs: [OpInt(n)], typeHint: 'i64'));
    return v;
  }

  /// `const v, Int(0) : ref<LispyPair>` — the runtime nil sentinel.
  String emitNil() {
    final v = fresh();
    emit(IIRInstr(
        op: 'const', dest: v, srcs: [const OpInt(0)], typeHint: refPair));
    return v;
  }

  /// `const v, Var(name) : symbol` — the IIR convention the runtime
  /// interns into a symbol value.
  String emitSymbol(String name) {
    final v = fresh();
    emit(IIRInstr(
        op: 'const', dest: v, srcs: [OpVar(name)], typeHint: 'symbol'));
    return v;
  }

  /// `call_builtin v, [Var(builtin), args…] : type_hint`.
  /// `mayAlloc` is set for `cons`, which heap-allocates.
  String emitBuiltin(String builtin, List<String> args, String typeHint) {
    final v = fresh();
    final srcs = <Operand>[OpVar(builtin)];
    srcs.addAll(args.map(OpVar.new));
    final instr =
        IIRInstr(op: 'call_builtin', dest: v, srcs: srcs, typeHint: typeHint);
    instr.mayAlloc = builtin == 'cons';
    emit(instr);
    return v;
  }

  /// `mov dest, src` — copy a register's value.
  void emitMov(String dest, String src) {
    emit(IIRInstr(
        op: 'mov', dest: dest, srcs: [OpVar(src)], typeHint: 'ref<any>'));
  }

  /// `label NAME` — a branch-target marker.
  void emitLabel(String name) {
    emit(IIRInstr(op: 'label', srcs: [OpVar(name)], typeHint: 'void'));
  }

  /// `jmp NAME` — unconditional branch.
  void emitJmp(String target) {
    emit(IIRInstr(op: 'jmp', srcs: [OpVar(target)], typeHint: 'void'));
  }

  /// `jmp_if_false cond, NAME` — branch to `NAME` when `cond` is
  /// falsy.
  void emitJmpIfFalse(String cond, String target) {
    emit(IIRInstr(
        op: 'jmp_if_false',
        srcs: [OpVar(cond), OpVar(target)],
        typeHint: 'void'));
  }
}

/// A short description of an expression's *kind*, for error
/// messages — never recurses into the structure. Every caller
/// passes a value already known not to be a symbol, so only
/// `Pair` (`list`) reaches the fallthrough.
String _kindOf(Shape shape) {
  if (shape is ShapeNil) {
    return 'empty list';
  }
  if (shape is ShapeInt) {
    return 'integer';
  }
  return 'list';
}

/// True iff [sx] is a list whose first element is the symbol
/// [head].
bool _isFormHeadedBy(Sx sx, String head) {
  final shape = sx.shape;
  if (shape is! ShapePair) {
    return false;
  }
  final car = shape.cell.car.shape;
  return car is ShapeSymbol && car.name == head;
}

/// True iff [sx] is a `(LAMBDA …)` form.
bool _isLambdaForm(Sx sx) => _isFormHeadedBy(sx, 'LAMBDA');

/// True iff [sx] is a `(LABEL …)` form.
bool _isLabelForm(Sx sx) => _isFormHeadedBy(sx, 'LABEL');

/// Destructure a `(LAMBDA (p1 … pn) body)` form into its parameter
/// names and body.
(List<String>, Sx) _lambdaParts(Shape lambda) {
  final items = _properList(lambda);
  if (items == null) {
    throw CompileError('malformed LAMBDA (improper list)');
  }
  if (items.length != 3) {
    throw CompileError('a LAMBDA must be `(LAMBDA (params) body)` \u2014 3 '
        'elements, got ${items.length}');
  }
  final paramList = _properList(items[1].shape);
  if (paramList == null) {
    throw CompileError(
        'a LAMBDA parameter list must be a proper list `(p1 p2 …)`');
  }
  final params = <String>[];
  for (final p in paramList) {
    final s = p.shape;
    if (s is ShapeSymbol) {
      params.add(s.name);
    } else {
      throw CompileError('a LAMBDA parameter must be a symbol, got a '
          '${_kindOf(s)}');
    }
  }
  final seen = <String>{};
  for (final p in params) {
    if (!seen.add(p)) {
      throw CompileError('duplicate LAMBDA parameter `$p`');
    }
  }
  return (params, items[2]);
}

/// Destructure a `(LABEL name (LAMBDA (params) body))` form into
/// the labelled name and the inner `LAMBDA` form.
(String, Sx) _labelParts(Shape label) {
  final items = _properList(label);
  if (items == null) {
    throw CompileError('malformed LABEL (improper list)');
  }
  if (items.length != 3) {
    throw CompileError('a LABEL must be `(LABEL name (LAMBDA (params) body))` '
        '\u2014 3 elements, got ${items.length}');
  }
  final nameShape = items[1].shape;
  if (nameShape is! ShapeSymbol) {
    throw CompileError('a LABEL name must be a symbol, got a '
        '${_kindOf(nameShape)}');
  }
  if (!_isLambdaForm(items[2])) {
    throw CompileError('the body of a LABEL must be a LAMBDA form \u2014 '
        '`(LABEL name (LAMBDA (params) body))`');
  }
  return (nameShape.name, items[2]);
}

/// The elements of a proper list (a cell chain that ends in `Nil`).
/// Returns null if the chain is improper (ends in a dotted tail).
List<Sx>? _properList(Shape shape) {
  final items = <Sx>[];
  var cur = shape;
  while (true) {
    if (cur is ShapePair) {
      items.add(cur.cell.car);
      cur = cur.cell.cdr;
    } else if (cur is ShapeNil) {
      return items;
    } else {
      return null;
    }
  }
}

/// Collect the **free symbols** of [expr] — every symbol referenced
/// in a variable position that is not in [bound] — into [out].
/// Binders are respected (nested `LAMBDA`/`LABEL`, `QUOTE`
/// subtrees), and calling a labelled function transitively pulls
/// in *its* captures.
void _collectFreeSymbols(Shape expr, Set<String> bound,
    Map<String, (String, int, List<String>)> fns, SplayTreeSet<String> out) {
  if (expr is ShapeInt || expr is ShapeNil) {
    return;
  }
  if (expr is ShapeSymbol) {
    if (!bound.contains(expr.name)) {
      out.add(expr.name);
    }
    return;
  }
  final items = _properList(expr);
  if (items == null) {
    // Improper/dotted list: walk the car-spine iteratively.
    var cur = expr;
    while (cur is ShapePair) {
      _collectFreeSymbols(cur.cell.car.shape, bound, fns, out);
      cur = cur.cell.cdr;
    }
    _collectFreeSymbols(cur, bound, fns, out);
    return;
  }
  // Recognise the binding / quoting forms by their head symbol.
  final head = items[0].shape;
  if (head is ShapeSymbol) {
    if (head.name == 'QUOTE') {
      return;
    }
    if (head.name == 'LAMBDA' && items.length == 3) {
      final inner = Set.of(bound);
      final ps = _properList(items[1].shape);
      if (ps != null) {
        for (final p in ps) {
          final s = p.shape;
          if (s is ShapeSymbol) {
            inner.add(s.name);
          }
        }
      }
      _collectFreeSymbols(items[2].shape, inner, fns, out);
      return;
    }
    if (head.name == 'LABEL' && items.length == 3) {
      final inner = Set.of(bound);
      final n = items[1].shape;
      if (n is ShapeSymbol) {
        inner.add(n.name);
      }
      _collectFreeSymbols(items[2].shape, inner, fns, out);
      return;
    }
    final captured = fns[head.name];
    if (captured != null) {
      for (final c in captured.$3) {
        if (!bound.contains(c)) {
          out.add(c);
        }
      }
    }
  }
  // Generic form: every element is a subexpression to scan.
  for (final it in items) {
    _collectFreeSymbols(it.shape, bound, fns, out);
  }
}

/// Check that [args] has exactly [n] elements, returning them
/// unchanged.
List<Sx> _expectArity(String form, List<Sx> args, int n) {
  if (args.length == n) {
    return args;
  }
  throw CompileError('`$form` expects $n argument(s), got ${args.length}');
}
