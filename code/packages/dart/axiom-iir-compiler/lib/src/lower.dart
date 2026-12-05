/// The lowering pass from `axiom-parser`'s generic [ASTNode] CST
/// to [IIRModule], **v0.1.0**.
///
/// The Dart lane of the Rust `axiom-iir-compiler` crate's `lower`
/// module (plus `compile_source`): `program` is a SINGLE expression
/// (`axiom.grammar`'s own `program = expr`), so unlike every
/// sibling frontend there is no `env`/binding threading at all — a
/// bare `NAME` is always a free symbol, and `x := e` lowers `e` and
/// returns its value without binding anything.
library;

import 'package:coding_adventures_axiom_parser/axiom_parser.dart';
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

/// An error encountered during Axiom → IIR lowering.
///
/// Thrown (rather than returned) following the lane convention for
/// the reference's `Result<_, AxiomIirError>`.
class AxiomIirError implements Exception {
  const AxiomIirError(
      {required this.message, required this.line, required this.column});

  /// Human-readable explanation.
  final String message;

  /// 1-based source line.
  final int line;

  /// 1-based source column.
  final int column;

  @override
  bool operator ==(Object other) =>
      other is AxiomIirError &&
      other.message == message &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(message, line, column);

  @override
  String toString() => 'AxiomIirError at $line:$column: $message';
}

/// Lower a parsed Axiom CST (rooted at the `program` rule, a SINGLE
/// expression) into an [IIRModule].
IIRModule compile(ASTNode tree, String moduleName) =>
    _Lowerer()._lowerFile(tree, moduleName);

/// Parse [source] as a single Axiom expression and lower it into an
/// [IIRModule] in one step.
///
/// Needs no worker-thread stack enlargement, for the same reason
/// the reference doesn't: the parser's own `maxRuleDepth` (140) is
/// already documented safe on a bare default stack.
IIRModule compileSource(String source, String moduleName) {
  final ASTNode tree;
  try {
    tree = parseAxiom(source);
  } on LexerError catch (e) {
    throw AxiomIirError(message: 'parse error: $e', line: 1, column: 1);
  } on GrammarParseError catch (e) {
    throw AxiomIirError(message: 'parse error: $e', line: 1, column: 1);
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

/// Unlike every sibling crate's `Lowerer`, this one has **no**
/// mutable environment at all: a single-expression program can never
/// reference a binding from an earlier statement, because there is
/// no earlier statement.
class _Lowerer {
  final List<IIRInstr> _instrs = [];
  int _tmp = 0;

  // Top level: `program = expr ;` -- a SINGLE expression.

  IIRModule _lowerFile(ASTNode program, String moduleName) {
    if (program.ruleName != 'program') {
      throw _errAt(
          program, 'expected `program` root, got `${program.ruleName}`');
    }

    // `_lowerNode` peels `program`'s own single child away via
    // `_unwrapSingle` before dispatching -- safe to call directly on
    // the root.
    final finalVal = _lowerNode(program, 0);

    _emit(IIRInstr(op: 'ret', srcs: [OpVar(finalVal.reg)], typeHint: 'any'));

    final main = IIRFunction(
        name: 'main', params: [], returnType: 'any', instructions: _instrs);
    main.registerCount = _tmp;

    final module = IIRModule(name: moduleName, language: 'axiom');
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
      case 'if_expr':
        throw _errUnsupported(n, 'if/then/else');
      case 'declared_define':
      case 'undeclared_define':
        throw _errUnsupported(n, 'function definitions');
      case 'assignment':
        return _lowerAssignment(n, depth);
      case 'declaration':
        throw _errUnsupported(n, 'declaration (a : T)');
      case 'has_query':
        throw _errUnsupported(n, 'category-membership query (D has C)');
      case 'comparison':
        throw _errUnsupported(n, 'comparisons (=, ~=, <, >, <=, >=)');
      case 'coercion':
        throw _errUnsupported(n, 'coercion (e :: T)');
      case 'additive':
      case 'multiplicative':
        return _lowerBinaryChain(n, depth);
      case 'unary':
        return _lowerUnary(n, depth);
      case 'power':
        throw _errUnsupported(n, 'exponentiation (^)');
      case 'postfix':
        return _lowerPostfix(n, depth);
      case 'atom':
        return _lowerFirstNode(n, depth);
      case 'list_literal':
        throw _errUnsupported(n, 'list literals ([...])');
      case 'group':
        return _lowerGroup(n, depth);
      case 'call_args':
        throw _errAt(
            n, '`call_args` cannot be lowered as a standalone expression');
      case 'arglist':
        throw _errAt(n, 'an arglist cannot be lowered as a scalar expression');
      case 'elem_list':
        throw _errAt(
            n, 'an elem_list cannot be lowered as a scalar expression');
      case 'type_expr':
        throw _errAt(
            n, 'a bare type expression is not a value-producing expression');
      default:
        throw _errAt(n, 'no lowering for rule `${n.ruleName}`');
    }
  }

  /// Lower a raw token (a literal or a bare symbol). Axiom has real
  /// `STRING` tokens — v0 rejects them, matching its treatment of
  /// every other out-of-scope literal kind.
  _Lowered _lowerToken(Token token) {
    switch (token.type) {
      case 'NUMBER':
        return _lowerNumber(token.value, token);
      case 'NAME':
        return _emitSymbol(token.value);
      case 'STRING':
        throw _errUnsupportedTok(token, 'string literals');
      default:
        // Operator spellings are printable ASCII, where Rust's
        // `{:?}` is plain double quotes — exactly this.
        throw AxiomIirError(
            message: 'unexpected token `${token.type}` = "${token.value}"',
            line: token.line,
            column: token.column);
    }
  }

  /// Parse a `NUMBER` lexeme. This does **not** fall back to a float
  /// for a too-large integer — v0 has no float representation at
  /// all.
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

  /// `assignment = NAME ASSIGN expr ;` — the grammar guarantees a
  /// bare NAME target, so there is nothing to disambiguate. The
  /// assigned value is lowered and returned, but never bound
  /// anywhere — there is no later statement in the same compiled
  /// module that could ever read it back.
  _Lowered _lowerAssignment(ASTNode node, int depth) {
    final hasName =
        node.children.whereType<Token>().any((t) => t.type == 'NAME');
    if (!hasName) {
      throw _errAt(node, 'malformed assignment: missing name');
    }
    final rhsNodes = node.children.whereType<ASTNode>();
    if (rhsNodes.isEmpty) {
      throw _errAt(node, 'malformed assignment: missing right-hand side');
    }
    return _lowerNode(rhsNodes.first, depth + 1);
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
          throw _errAt(node,
              'this division does not divide evenly; the exact result would be a rational, which is not representable in v0 (see axiom-iir-vm.md)');
        }
        throw _errAt(node,
            'this division cannot be evaluated in v0 (i64::MIN / -1 is not representable)');
      }
      throw _errAt(node,
          'division of a non-literal value cannot be verified exact at compile time in v0 (only literal / literal is supported); see axiom-iir-vm.md');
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

  /// `unary = MINUS unary | power ;` — Axiom's grammar has no
  /// unary-plus alternative.
  ///
  /// No single-child passthrough arm: `_unwrapSingle` peels
  /// single-child nodes before dispatch, so only the 2-child
  /// (MINUS + operand) shape — or malformed nodes — arrive here.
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

  /// `postfix = atom [ call_args ] ;` — a bare atom (no call suffix)
  /// passes through; any call suffix is rejected (v0 has no
  /// user-defined functions to call).
  _Lowered _lowerPostfix(ASTNode node, int depth) {
    final hasCall = node.children
        .whereType<ASTNode>()
        .any((n) => n.ruleName == 'call_args');
    if (hasCall) {
      throw _errUnsupported(node, 'function calls (e.g. f(x))');
    }
    final bases = node.children.whereType<ASTNode>();
    if (bases.isEmpty) {
      throw _errAt(node, 'postfix has no base');
    }
    return _lowerNode(bases.first, depth + 1);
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

  AxiomIirError _errAt(ASTNode node, String message) => AxiomIirError(
      message: message,
      line: node.startLine ?? 1,
      column: node.startColumn ?? 1);

  AxiomIirError _errUnsupported(ASTNode node, String what) => _errAt(node,
      '$what are not supported in this v0 slice \u2014 see axiom-iir-vm.md');

  AxiomIirError _errUnsupportedTok(Token token, String what) => AxiomIirError(
      message:
          '$what are not supported in this v0 slice \u2014 see axiom-iir-vm.md',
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

/// Map an arithmetic token type to its canonical IR head.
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
