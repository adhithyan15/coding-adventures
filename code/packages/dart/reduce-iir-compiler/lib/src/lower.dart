/// The lowering pass from `reduce-parser`'s generic [ASTNode] CST
/// to [IIRModule], **v0.1.0**.
///
/// The Dart lane of the Rust `reduce-iir-compiler` crate's `lower`
/// module (plus `compile_source`): a multi-line worksheet is a
/// sequence of `statement_line`s; compiling one returns the last
/// statement's value, and an empty program evaluates to nil.
library;

import 'package:coding_adventures_reduce_parser/reduce_parser.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;

/// Maximum expression-nesting depth for *this lane's own* lowering
/// recursion — mirrors every sibling frontend's identically-named
/// guard.
const int maxExprDepth = 256;

/// IIR type-hint string for the nil / cons reference type.
const String refPair = 'ref<LispyPair>';

const int _i64min = -9223372036854775808;
final BigInt _bigI64Min = BigInt.from(_i64min);
final BigInt _bigI64Max = BigInt.from(9223372036854775807);

/// An error encountered during Reduce → IIR lowering.
///
/// Thrown (rather than returned) following the lane convention for
/// the reference's `Result<_, ReduceIirError>`.
class ReduceIirError implements Exception {
  const ReduceIirError(
      {required this.message, required this.line, required this.column});

  /// Human-readable explanation.
  final String message;

  /// 1-based source line.
  final int line;

  /// 1-based source column.
  final int column;

  @override
  bool operator ==(Object other) =>
      other is ReduceIirError &&
      other.message == message &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(message, line, column);

  @override
  String toString() => 'ReduceIirError at $line:$column: $message';
}

/// Lower a parsed Reduce worksheet (rooted at `program`) into an
/// [IIRModule].
IIRModule compile(ASTNode tree, String moduleName) =>
    _Lowerer()._lowerFile(tree, moduleName);

/// Parse [source] as a Reduce worksheet and lower it into an
/// [IIRModule] in one step.
///
/// Needs no worker-thread stack enlargement: the parser's own
/// `maxRuleDepth` is already small enough to recurse on a bare
/// default stack, and lowering recurses no deeper than the CST the
/// parser hands back, with its own [maxExprDepth] tripwire on top.
///
/// Parse failures fold into `ReduceIirError("parse error: ...")`
/// at 1:1, exactly like the reference's own mapping (which reports
/// the parser message with fixed positions). `parseReduce` is used
/// rather than `tryParseReduce` so the message survives (the
/// nullable wrapper discards it).
IIRModule compileSource(String source, String moduleName) {
  final ASTNode tree;
  try {
    tree = parseReduce(source);
  } on LexerError catch (e) {
    throw ReduceIirError(message: 'parse error: $e', line: 1, column: 1);
  } on GrammarParseError catch (e) {
    throw ReduceIirError(message: 'parse error: $e', line: 1, column: 1);
  }
  return compile(tree, moduleName);
}

/// The lowered value of one CST node: the IIR register holding it,
/// plus two facts used only to decide how a *later* arithmetic step
/// may combine it — never observed by the emitted IIR itself.
class _Lowered {
  const _Lowered(
      {required this.reg, required this.concrete, required this.literal});

  /// The register this value lives in.
  final String reg;

  /// `true` if this value was built purely from integer literals
  /// combined via `+`/`-`/`*`/`/`/unary negate — i.e. it contains no
  /// free symbol anywhere.
  final bool concrete;

  /// Non-null only when this value is a *direct* integer-literal
  /// token (or the statically-known result of combining such
  /// literals) — used exclusively by the `/` exactness check.
  final int? literal;
}

/// Unlike the single-expression frontends, this lowerer threads a
/// mutable environment through the worksheet: each statement sees
/// the assignments of every statement before it.
class _Lowerer {
  final List<IIRInstr> _instrs = [];
  final Map<String, _Lowered> _env = {};
  int _tmp = 0;

  // Top level: `program = { statement_line } [ statement ]` — a
  // multi-line worksheet where the final statement may be bare
  // (no trailing `;`/`$` required). An empty program evaluates to
  // nil.

  IIRModule _lowerFile(ASTNode program, String moduleName) {
    if (program.ruleName != 'program') {
      throw _errAt(
          program, 'expected `program` root, got `${program.ruleName}`');
    }

    _Lowered? last;
    for (final child in program.children.whereType<ASTNode>()) {
      final ASTNode? statementNode;
      if (child.ruleName == 'statement_line') {
        // A blank/terminator-only line has no `statement` child at
        // all — skip it.
        final statements = child.children
            .whereType<ASTNode>()
            .where((n) => n.ruleName == 'statement');
        statementNode = statements.isEmpty ? null : statements.first;
      } else if (child.ruleName == 'statement') {
        statementNode = child;
      } else {
        statementNode = null;
      }
      if (statementNode == null) {
        continue;
      }
      last = _lowerNode(statementNode, 0);
    }
    final finalVal = last ?? _emitNil();

    _emit(IIRInstr(op: 'ret', srcs: [OpVar(finalVal.reg)], typeHint: 'any'));

    final main = IIRFunction(
        name: 'main', params: [], returnType: 'any', instructions: _instrs);
    main.registerCount = _tmp;

    final module = IIRModule(name: moduleName, language: 'reduce');
    module.functions.add(main);
    module.entryPoint = 'main';

    // No `validate()` check: the emitter below only produces
    // single-function, entry-pointed, string/label-free modules,
    // which validate clean by construction, so the reference's
    // internal-error arm is unreachable (it exists to catch emitter
    // bugs, which the corpus-wide validation edge test guards
    // instead).
    return module;
  }

  // Dispatch.

  _Lowered _lowerNode(ASTNode node, int depth) {
    if (depth > maxExprDepth) {
      throw _errAt(
          node, 'expression nesting too deep (exceeds $maxExprDepth levels)');
    }
    switch (_unwrapSingle(node)) {
      case _TokenLeaf(:final token):
        return _lowerToken(token);
      case _NodeInner(:final node):
        return _lowerRule(node, depth);
    }
  }

  _Lowered _lowerRule(ASTNode n, int depth) {
    switch (n.ruleName) {
      case 'program':
        throw _errAt(n, 'nested program node is not an expression');
      case 'statement_line':
      case 'statement':
      case 'expr':
      case 'atom':
        return _lowerFirstNode(n, depth);
      case 'if_expr':
        throw _errUnsupported(n, 'if/then/else');
      case 'group_expr':
        throw _errUnsupported(n, '<< ... >> group statements');
      case 'assignment':
        return _lowerAssignment(n, depth);
      case 'logical_or':
      case 'logical_and':
      case 'logical_not':
        throw _errUnsupported(n, "'and'/'or'/'not' logical expressions");
      case 'comparison':
        throw _errUnsupported(n, 'comparisons (=, neq, <, >, <=, >=)');
      case 'cons':
        throw _errUnsupported(n, 'cons (a . b)');
      case 'additive':
      case 'multiplicative':
        return _lowerBinaryChain(n, depth);
      case 'unary':
        return _lowerUnary(n, depth);
      case 'power':
        throw _errUnsupported(n, 'exponentiation (^ / **)');
      case 'postfix':
        return _lowerPostfix(n, depth);
      case 'list_literal':
        throw _errUnsupported(n, 'list literals ({...})');
      case 'arglist':
        throw _errAt(n, 'an arglist cannot be lowered as a scalar expression');
      case 'group':
        return _lowerGroup(n, depth);
      default:
        throw _errAt(n, 'no lowering for rule `${n.ruleName}`');
    }
  }

  /// Lower a raw token (a literal or a bare symbol). Reduce has no
  /// `STRING` token and no boolean literal keywords, so only
  /// `NUMBER`/`NAME` arms exist.
  _Lowered _lowerToken(Token token) {
    switch (token.type) {
      case 'NUMBER':
        return _lowerNumber(token.value, token);
      case 'NAME':
        return _symbolRef(token.value);
      default:
        // Operator spellings are printable ASCII, where Rust's
        // `{:?}` is plain double quotes — exactly this.
        throw ReduceIirError(
            message: 'unexpected token `${token.type}` = "${token.value}"',
            line: token.line,
            column: token.column);
    }
  }

  /// Parse a `NUMBER` lexeme. This does **not** fall back to a float
  /// for a too-large integer — v0 has no float representation at
  /// all, so float-looking and absurdly-large inputs are all hard
  /// errors here.
  _Lowered _lowerNumber(String text, Token token) {
    if (text.contains('.') || text.contains('e') || text.contains('E')) {
      throw _errUnsupportedTok(
          token, 'floating-point literals (not representable in v0)');
    }
    final v = int.tryParse(text);
    if (v == null) {
      throw _errUnsupportedTok(token,
          'an integer literal too large for i64 (bignum is not representable in v0)');
    }
    return _emitInt(v);
  }

  /// A bare `NAME` — either an assigned register or, if the name was
  /// never assigned, a free symbol for later symbolic combination.
  ///
  /// Note the literal is *always* cleared here, even for a bound
  /// name whose value is statically known: a register is not a
  /// direct literal token.
  _Lowered _symbolRef(String name) {
    final bound = _env[name];
    if (bound == null) {
      return _emitSymbol(name);
    }
    return _Lowered(reg: bound.reg, concrete: bound.concrete, literal: null);
  }

  /// `assignment = logical_or [ ASSIGN expr ] ;` — Reduce has
  /// exactly one assignment token, so `x := 5` and
  /// `h(l, m) := body` disambiguate purely by whether the LHS is a
  /// bare `NAME`: a bare name is plain assignment, anything else
  /// is rejected as an unsupported procedure definition *before*
  /// it can fall through to the generic call rejection.
  ///
  /// The assigned value is both bound in the environment (so later
  /// statements see `x`) and returned as this node's value.
  _Lowered _lowerAssignment(ASTNode node, int depth) {
    final kids = node.children.toList();
    var op = -1;
    for (var i = 0; i < kids.length; i++) {
      final k = kids[i];
      if (k is Token && k.type == 'ASSIGN') {
        op = i;
        break;
      }
    }
    if (op == -1) {
      return _lowerFirstNode(node, depth);
    }
    if (op == 0 || op + 1 >= kids.length) {
      throw _errAt(node, 'malformed assignment node');
    }
    final target = _bareName(kids[op - 1]);
    if (target == null) {
      throw _errUnsupported(node,
          'procedure definition (h(l, m) := body) -- v0 has no user-defined-procedure support');
    }
    final rhs = _lowerChild(kids[op + 1], depth + 1);
    _env[target] = rhs;
    return rhs;
  }

  /// Peel single-child wrappers; succeed only for exactly one bare
  /// `NAME` token.
  String? _bareName(Object child) {
    switch (_unwrapSingleObj(child)) {
      case _TokenLeaf(:final token):
        return token.type == 'NAME' ? token.value : null;
      case _NodeInner():
        return null;
    }
  }

  /// `additive`/`multiplicative` — a left-associative binary chain of
  /// `+`/`-`/`*`/`/`.
  _Lowered _lowerBinaryChain(ASTNode node, int depth) {
    _checkChainLength(node);
    final children = node.children.iterator;
    if (!children.moveNext()) {
      throw _errAt(node, 'empty binary chain');
    }
    var result = _lowerChild(children.current, depth + 1);
    while (children.moveNext()) {
      final opChild = children.current;
      final head = opChild is Token ? _binaryHead(opChild.type) : null;
      if (head == null) {
        throw _errAt(node, 'expected a binary operator');
      }
      if (!children.moveNext()) {
        throw _errAt(node, 'binary operator with no right operand');
      }
      final rhs = _lowerChild(children.current, depth + 1);
      result = _combine(head, result, rhs, node);
    }
    return result;
  }

  /// Combine `lhs op rhs` for `op` one of `Add`/`Sub`/`Mul`/`Div`.
  /// `/` only takes the evaluated path when both direct operands are
  /// literal integer tokens at this exact node and their quotient is
  /// exact; a symbolic operand falls back to inert data; anything
  /// else is rejected.
  _Lowered _combine(String head, _Lowered lhs, _Lowered rhs, ASTNode node) {
    if (head == sir.div) {
      if (!lhs.concrete || !rhs.concrete) {
        return _inertApply(sir.div, [lhs, rhs]);
      }
      final a = lhs.literal;
      final b = rhs.literal;
      if (a != null && b != null) {
        if (b == 0) {
          throw _errAt(node, 'division by zero');
        }
        // `%` signs differ from Rust here, but only zero-ness is
        // observed, which is identical.
        final r = _checkedRem(a, b);
        if (r == 0) {
          // Exact: the divisor is nonzero and this is not MIN/-1
          // (the remainder check just proved both), so `~/` cannot
          // throw.
          final reg = _emitBuiltin('/', [lhs.reg, rhs.reg], 'i64');
          return _Lowered(reg: reg, concrete: true, literal: a ~/ b);
        }
        if (r != null) {
          throw _errAt(
              node,
              'this division does not divide evenly; the exact result would be a rational, '
              'which is not representable in v0 (see reduce-iir-vm.md)');
        }
        throw _errAt(node,
            'this division cannot be evaluated in v0 (i64::MIN / -1 is not representable)');
      }
      throw _errAt(
          node,
          'division of a non-literal value cannot be verified exact at compile time in v0 '
          '(only literal / literal is supported); see reduce-iir-vm.md');
    }

    if (lhs.concrete && rhs.concrete) {
      final opName = _opSymbolFor(head);
      final reg = _emitBuiltin(opName, [lhs.reg, rhs.reg], 'i64');
      final a = lhs.literal;
      final b = rhs.literal;
      final int? literal;
      if (a != null && b != null) {
        if (head == sir.add) {
          literal = _checkedAdd(a, b);
        } else if (head == sir.sub) {
          literal = _checkedSub(a, b);
        } else {
          // `head` is Mul here: Div exits above, and `combine` is
          // only called with heads from `_binaryHead`.
          literal = _checkedMul(a, b);
        }
      } else {
        literal = null;
      }
      return _Lowered(reg: reg, concrete: true, literal: literal);
    } else {
      return _inertApply(head, [lhs, rhs]);
    }
  }

  /// `unary = MINUS unary | power ;` — Reduce's grammar has no
  /// unary-plus alternative at all, so a two-child node always
  /// negates (its first child is never even inspected).
  ///
  /// No single-child passthrough arm: `_unwrapSingle` peels
  /// single-child nodes before dispatch, so only the 2-child
  /// (operator + operand) shape — or malformed nodes — arrive here.
  /// (The reference's `1 =>` arm is dead for the same reason.)
  _Lowered _lowerUnary(ASTNode node, int depth) {
    if (node.children.length != 2) {
      throw _errAt(node, 'malformed unary node');
    }
    final operand = _lowerChild(node.children[1], depth + 1);
    if (operand.concrete) {
      final reg = _emitBuiltin('-', [operand.reg], 'i64');
      final lit = operand.literal;
      return _Lowered(
          reg: reg,
          concrete: true,
          literal: lit == null ? null : _checkedNeg(lit));
    } else {
      return _inertApply(sir.neg, [operand]);
    }
  }

  /// `postfix = atom { LPAREN [ arglist ] RPAREN } ;` — a bare atom
  /// (no call suffix) passes through; any call suffix is rejected
  /// (v0 has no user-defined procedures/arrays to call or index).
  _Lowered _lowerPostfix(ASTNode node, int depth) {
    final hasCall =
        node.children.whereType<Token>().any((t) => t.type == 'LPAREN');
    if (hasCall) {
      throw _errUnsupported(
          node, 'function calls / array subscripts (e.g. f(x))');
    }
    if (node.children.isEmpty) {
      throw _errAt(node, 'postfix has no base');
    }
    return _lowerChild(node.children.first, depth + 1);
  }

  /// `group = LPAREN expr RPAREN ;` — grouping only.
  _Lowered _lowerGroup(ASTNode node, int depth) {
    final inners = node.children.whereType<ASTNode>();
    if (inners.isEmpty) {
      throw _errAt(node, 'empty group `( )`');
    }
    return _lowerNode(inners.first, depth + 1);
  }

  // Emission helpers.

  String _fresh() {
    final name = 'v${_tmp}';
    _tmp += 1;
    return name;
  }

  void _emit(IIRInstr instr) {
    _instrs.add(instr);
  }

  _Lowered _emitInt(int n) {
    final reg = _fresh();
    _emit(IIRInstr(op: 'const', dest: reg, srcs: [OpInt(n)], typeHint: 'i64'));
    return _Lowered(reg: reg, concrete: true, literal: n);
  }

  _Lowered _emitSymbol(String name) {
    final reg = _fresh();
    _emit(IIRInstr(
        op: 'const', dest: reg, srcs: [OpVar(name)], typeHint: 'symbol'));
    return _Lowered(reg: reg, concrete: false, literal: null);
  }

  _Lowered _emitNil() {
    final reg = _fresh();
    _emit(IIRInstr(
        op: 'const', dest: reg, srcs: [const OpInt(0)], typeHint: refPair));
    return _Lowered(reg: reg, concrete: false, literal: null);
  }

  String _emitBuiltin(String name, List<String> args, String typeHint) {
    final reg = _fresh();
    final srcs = <Operand>[OpVar(name)];
    srcs.addAll(args.map(OpVar.new));
    _emit(IIRInstr(
        op: 'call_builtin', dest: reg, srcs: srcs, typeHint: typeHint));
    return reg;
  }

  /// Materialise an unevaluated `Apply(head, args)` as an inert
  /// `cons`-chain `(head arg0 arg1 …)`.
  _Lowered _inertApply(String head, List<_Lowered> args) {
    final headReg = _emitSymbol(head).reg;
    var acc = _emitNil().reg;
    for (final arg in args.reversed) {
      acc = _emitBuiltin('cons', [arg.reg, acc], refPair);
    }
    final reg = _emitBuiltin('cons', [headReg, acc], refPair);
    return _Lowered(reg: reg, concrete: false, literal: null);
  }

  // Guards.

  /// Reject a same-precedence operator chain (`additive`/
  /// `multiplicative`) with more than `maxExprDepth` operands.
  void _checkChainLength(ASTNode node) {
    final operandCount = node.children.whereType<ASTNode>().length;
    if (operandCount > maxExprDepth) {
      throw _errAt(node,
          'expression chain too long ($operandCount operands, exceeds $maxExprDepth)');
    }
  }

  // Small helpers.

  _Lowered _lowerFirstNode(ASTNode node, int depth) {
    final kids = node.children.whereType<ASTNode>();
    if (kids.isEmpty) {
      throw _errAt(node, '`${node.ruleName}` has no expression child');
    }
    return _lowerNode(kids.first, depth + 1);
  }

  _Lowered _lowerChild(Object child, int depth) {
    if (child is ASTNode) {
      return _lowerNode(child, depth);
    }
    return _lowerToken(child as Token);
  }

  ReduceIirError _errAt(ASTNode node, String message) => ReduceIirError(
      message: message,
      line: node.startLine ?? 1,
      column: node.startColumn ?? 1);

  ReduceIirError _errUnsupported(ASTNode node, String what) => _errAt(node,
      '$what are not supported in this v0 slice \u2014 see reduce-iir-vm.md');

  ReduceIirError _errUnsupportedTok(Token token, String what) => ReduceIirError(
      message:
          '$what are not supported in this v0 slice \u2014 see reduce-iir-vm.md',
      line: token.line,
      column: token.column);
}

/// Peel away single-child wrapper nodes until reaching a node with
/// structure (or a leaf token).
_Unwrapped _unwrapSingle(ASTNode node) {
  var current = node;
  while (true) {
    if (current.children.length != 1) {
      return _NodeInner(current);
    }
    final only = current.children[0];
    if (only is ASTNode) {
      current = only;
    } else {
      return _TokenLeaf(only as Token);
    }
  }
}

/// Peel a raw child which may itself be a token.
_Unwrapped _unwrapSingleObj(Object child) {
  if (child is Token) {
    return _TokenLeaf(child);
  }
  return _unwrapSingle(child as ASTNode);
}

sealed class _Unwrapped {
  const _Unwrapped();
}

class _NodeInner extends _Unwrapped {
  const _NodeInner(this.node);
  final ASTNode node;
}

class _TokenLeaf extends _Unwrapped {
  const _TokenLeaf(this.token);
  final Token token;
}

/// Map an arithmetic token type to its canonical IR head. Note
/// `TIMES`, matching `reduce.tokens`'s own spelling (same as
/// Derive's `TIMES`, not Macsyma's `STAR`).
String? _binaryHead(String tokenType) {
  switch (tokenType) {
    case 'PLUS':
      return sir.add;
    case 'MINUS':
      return sir.sub;
    case 'TIMES':
      return sir.mul;
    case 'SLASH':
      return sir.div;
    default:
      return null;
  }
}

/// Map a canonical arithmetic head to the `call_builtin` name
/// `dynval-runtime` resolves it to. Only ever called for
/// Add/Sub/Mul (`combine` handles Div separately).
String _opSymbolFor(String head) {
  if (head == sir.add) {
    return '+';
  }
  if (head == sir.sub) {
    return '-';
  }
  // Mul: Div exits in `_combine` before this runs, and `_combine`
  // is only called with heads from `_binaryHead`.
  return '*';
}

/// Checked i64 arithmetic (Dart ints wrap silently): null on
/// overflow, exactly like Rust's `checked_*`.
int? _checkedAdd(int a, int b) {
  final r = BigInt.from(a) + BigInt.from(b);
  if (r < _bigI64Min || r > _bigI64Max) {
    return null;
  }
  return r.toInt();
}

/// Checked i64 subtraction. Returns null on overflow.
int? _checkedSub(int a, int b) {
  final r = BigInt.from(a) - BigInt.from(b);
  if (r < _bigI64Min || r > _bigI64Max) {
    return null;
  }
  return r.toInt();
}

/// Checked i64 multiplication. Returns null on overflow.
int? _checkedMul(int a, int b) {
  final r = BigInt.from(a) * BigInt.from(b);
  if (r < _bigI64Min || r > _bigI64Max) {
    return null;
  }
  return r.toInt();
}

/// Checked i64 negation. Returns null on i64::MIN.
int? _checkedNeg(int n) => n == _i64min ? null : -n;

/// Remainder for the `/` exactness check; null on i64::MIN / -1.
/// Callers check `b == 0` first (division by zero).
int? _checkedRem(int a, int b) {
  if (a == _i64min && b == -1) {
    return null;
  }
  return a % b;
}
