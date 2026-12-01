/// Lisp compiler: S-expression ASTs into bytecode.
///
/// The grammar has only 6 rules and never distinguishes `(define x 1)`
/// from `(+ 1 2)` — both are just "list" nodes. The compiler inspects
/// the first element of each list to assign meaning (special forms,
/// arithmetic, calls), tracks tail position for TCO, and threads jump
/// patching through `cond`. Mirrors the reference section for section.
library;

import 'package:coding_adventures_lisp_parser/lisp_parser.dart';

/// Bytecode operations, grouped by value range.
enum LispOp {
  loadConst(0x01),
  pop(0x02),
  loadNil(0x03),
  loadTrue(0x04),
  storeName(0x10),
  loadName(0x11),
  storeLocal(0x12),
  loadLocal(0x13),
  add(0x20),
  sub(0x21),
  mul(0x22),
  div(0x23),
  cmpEq(0x30),
  cmpLt(0x31),
  cmpGt(0x32),
  jump(0x40),
  jumpIfFalse(0x41),
  jumpIfTrue(0x42),
  makeClosure(0x50),
  callFunction(0x51),
  tailCall(0x52),
  ret(0x53),
  cons(0x70),
  car(0x71),
  cdr(0x72),
  makeSymbol(0x73),
  isAtom(0x74),
  isNil(0x75),
  print(0xa0),
  halt(0xff);

  const LispOp(this.code);

  /// The opcode byte value.
  final int code;
}

/// A single bytecode instruction: an opcode plus an optional operand
/// (constant index, name index, jump target, arg count).
class Instruction {
  const Instruction(this.opcode, [this.operand]);

  /// Create an instruction with no operand.
  const Instruction.bare(LispOp opcode) : this(opcode);

  /// Create an instruction with an operand.
  const Instruction.withOperand(LispOp opcode, int operand)
      : this(opcode, operand);

  final LispOp opcode;
  final int? operand;

  @override
  bool operator ==(Object other) =>
      other is Instruction &&
      other.opcode == opcode &&
      other.operand == operand;

  @override
  int get hashCode => Object.hash(opcode, operand);

  @override
  String toString() => 'Instruction($opcode, $operand)';
}

/// A runtime value in the Lisp VM: stack slots, constants, variables.
sealed class Value {
  const Value();

  /// Falsy values: [ValueNil], `0`, `false`. Everything else is truthy.
  bool get isFalsy => switch (this) {
        ValueNil() => true,
        ValueBool(value: false) => true,
        ValueInteger(value: 0) => true,
        _ => false,
      };
}

final class ValueInteger extends Value {
  const ValueInteger(this.value);
  final int value;
  @override
  bool operator ==(Object other) =>
      other is ValueInteger && other.value == value;
  @override
  int get hashCode => Object.hash('int', value);
  @override
  String toString() => '$value';
}

final class ValueString extends Value {
  const ValueString(this.value);
  final String value;
  @override
  bool operator ==(Object other) =>
      other is ValueString && other.value == value;
  @override
  int get hashCode => Object.hash('str', value);
  @override
  String toString() => value;
}

final class ValueBool extends Value {
  const ValueBool(this.value);
  final bool value;
  @override
  bool operator ==(Object other) => other is ValueBool && other.value == value;
  @override
  int get hashCode => Object.hash('bool', value);
  @override
  String toString() => value ? 't' : 'nil';
}

final class ValueNil extends Value {
  const ValueNil();
  @override
  bool operator ==(Object other) => other is ValueNil;
  @override
  int get hashCode => 0;
  @override
  String toString() => 'nil';
}

final class ValueSymbol extends Value {
  const ValueSymbol(this.value);
  final String value;
  @override
  bool operator ==(Object other) =>
      other is ValueSymbol && other.value == value;
  @override
  int get hashCode => Object.hash('sym', value);
  @override
  String toString() => value;
}

final class ValueConsAddr extends Value {
  const ValueConsAddr(this.address);
  final int address;
  @override
  bool operator ==(Object other) =>
      other is ValueConsAddr && other.address == address;
  @override
  int get hashCode => Object.hash('cons', address);
  @override
  String toString() => '<cons @$address>';
}

final class ValueClosureAddr extends Value {
  const ValueClosureAddr(this.address);
  final int address;
  @override
  bool operator ==(Object other) =>
      other is ValueClosureAddr && other.address == address;
  @override
  int get hashCode => Object.hash('closure', address);
  @override
  String toString() => '<closure @$address>';
}

final class ValueCode extends Value {
  const ValueCode(this.code);
  final CodeObject code;
  @override
  bool operator ==(Object other) => other is ValueCode && other.code == code;
  @override
  int get hashCode => code.hashCode;
  @override
  String toString() => '<code>';
}

/// A compiled unit of Lisp code: instructions, constants, and names.
class CodeObject {
  CodeObject(
      {List<Instruction>? instructions,
      List<Value>? constants,
      List<String>? names})
      : instructions = instructions ?? [],
        constants = constants ?? [],
        names = names ?? [];

  final List<Instruction> instructions;
  final List<Value> constants;
  final List<String> names;

  @override
  bool operator ==(Object other) =>
      other is CodeObject &&
      _listEquals(other.instructions, instructions) &&
      _listEquals(other.constants, constants) &&
      _listEquals(other.names, names);

  @override
  int get hashCode => Object.hash(
        Object.hashAll(instructions),
        Object.hashAll(constants),
        Object.hashAll(names),
      );
}

bool _listEquals<T>(List<T> a, List<T> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// An error that occurs during compilation.
class CompileError implements Exception {
  const CompileError(this.message);

  final String message;

  @override
  String toString() => 'CompileError: $message';

  @override
  bool operator ==(Object other) =>
      other is CompileError && other.message == message;

  @override
  int get hashCode => message.hashCode;
}

LispOp? _arithmeticOp(String sym) {
  switch (sym) {
    case '+':
      return LispOp.add;
    case '-':
      return LispOp.sub;
    case '*':
      return LispOp.mul;
    case '/':
      return LispOp.div;
    default:
      return null;
  }
}

LispOp? _comparisonOp(String sym) {
  switch (sym) {
    case '=':
      return LispOp.cmpEq;
    case '<':
      return LispOp.cmpLt;
    case '>':
      return LispOp.cmpGt;
    default:
      return null;
  }
}

/// Parse strictly like Rust's `i64::from_str`: optional leading `-`
/// only (no `+`), ASCII digits, range-checked.
int _parseI64Strict(String value) {
  var digits = value;
  var neg = false;
  if (digits.startsWith('-')) {
    neg = true;
    digits = digits.substring(1);
  }
  if (digits.isEmpty) throw CompileError('Invalid number: $value');
  var result = BigInt.zero;
  for (var i = 0; i < digits.length; i++) {
    final unit = digits.codeUnitAt(i);
    if (unit < 0x30 || unit > 0x39) {
      throw CompileError('Invalid number: $value');
    }
    result = result * BigInt.from(10) + BigInt.from(unit - 0x30);
  }
  if (neg) result = -result;
  if (result < BigInt.from(-9223372036854775808) ||
      result > BigInt.from(9223372036854775807)) {
    throw CompileError('Invalid number: $value');
  }
  return result.toInt();
}

/// The Lisp compiler: S-expression ASTs into bytecode.
class Compiler {
  final List<Instruction> _instructions = [];
  final List<Value> _constants = [];
  final List<String> _names = [];
  bool _tailPosition = false;
  bool _inFunction = false;
  final List<Map<String, int>> _scopes = [];

  int _addConstant(Value value) {
    for (var i = 0; i < _constants.length; i++) {
      if (_constants[i] == value) return i;
    }
    final idx = _constants.length;
    _constants.add(value);
    return idx;
  }

  int _addName(String name) {
    for (var i = 0; i < _names.length; i++) {
      if (_names[i] == name) return i;
    }
    final idx = _names.length;
    _names.add(name);
    return idx;
  }

  void _emit(LispOp opcode) {
    _instructions.add(Instruction.bare(opcode));
  }

  void _emitWith(LispOp opcode, int operand) {
    _instructions.add(Instruction.withOperand(opcode, operand));
  }

  int _emitJump(LispOp opcode) {
    final idx = _instructions.length;
    _instructions.add(Instruction.withOperand(opcode, 0));
    return idx;
  }

  void _patchJump(int jumpIdx) {
    final target = _instructions.length;
    final old = _instructions[jumpIdx];
    _instructions[jumpIdx] = Instruction.withOperand(old.opcode, target);
  }

  /// Only the CURRENT (topmost) scope: outer variables are captured by
  /// the closure and read via LoadName, never LoadLocal.
  int? _getLocal(String name) {
    if (_scopes.isEmpty) return null;
    return _scopes.last[name];
  }

  void _compileProgram(List<SExpr> exprs) {
    for (var i = 0; i < exprs.length; i++) {
      _compileSexpr(exprs[i]);
      if (i < exprs.length - 1) {
        _emit(LispOp.pop);
      }
    }
  }

  void _compileSexpr(SExpr expr) {
    switch (expr) {
      case SAtom(kind: final kind, value: final value):
        _compileAtom(kind, value);
      case SList(children: final elements):
        _compileList(elements);
      case SDottedPair(elements: final elements, tail: final last):
        _compileList([...elements, last]);
      case SQuoted(inner: final inner):
        _compileQuotedDatum(inner);
    }
  }

  void _compileAtom(AtomKind kind, String value) {
    switch (kind) {
      case AtomKind.number:
        final idx = _addConstant(ValueInteger(_parseI64Strict(value)));
        _emitWith(LispOp.loadConst, idx);
      case AtomKind.string:
        final s =
            value.length >= 2 && value.startsWith('"') && value.endsWith('"')
                ? value.substring(1, value.length - 1)
                : value;
        final idx = _addConstant(ValueString(s));
        _emitWith(LispOp.loadConst, idx);
      case AtomKind.symbol:
        switch (value) {
          case 'nil':
            _emit(LispOp.loadNil);
          case 't':
            _emit(LispOp.loadTrue);
          default:
            final slot = _getLocal(value);
            if (slot != null) {
              _emitWith(LispOp.loadLocal, slot);
            } else {
              final idx = _addName(value);
              _emitWith(LispOp.loadName, idx);
            }
        }
    }
  }

  void _compileList(List<SExpr> elements) {
    if (elements.isEmpty) {
      _emit(LispOp.loadNil);
      return;
    }
    final first = elements.first;
    final String? sym =
        first is SAtom && first.kind == AtomKind.symbol ? first.value : null;
    if (sym != null) {
      switch (sym) {
        case 'define':
          return _compileDefine(elements);
        case 'lambda':
          return _compileLambda(elements);
        case 'cond':
          return _compileCond(elements);
        case 'quote':
          return _compileQuoteForm(elements);
        case 'cons':
          return _compileCons(elements);
        case 'car':
          return _compileUnaryOp(elements, LispOp.car);
        case 'cdr':
          return _compileUnaryOp(elements, LispOp.cdr);
        case 'atom':
          return _compileUnaryOp(elements, LispOp.isAtom);
        case 'eq':
          return _compileBinaryOp(elements, LispOp.cmpEq);
        case 'print':
          return _compileUnaryOp(elements, LispOp.print);
        case 'is-nil':
          return _compileUnaryOp(elements, LispOp.isNil);
        default:
          final arith = _arithmeticOp(sym);
          if (arith != null) return _compileBinaryOp(elements, arith);
          final cmp = _comparisonOp(sym);
          if (cmp != null) return _compileBinaryOp(elements, cmp);
          return _compileCall(elements);
      }
    }
    return _compileCall(elements);
  }

  void _compileDefine(List<SExpr> elements) {
    if (elements.length != 3) {
      throw CompileError(
          'define expects 2 arguments, got ${elements.length - 1}');
    }
    final nameExpr = elements[1];
    if (nameExpr is! SAtom || nameExpr.kind != AtomKind.symbol) {
      throw CompileError('define name must be a symbol');
    }
    final savedTail = _tailPosition;
    _tailPosition = false;
    _compileSexpr(elements[2]);
    _tailPosition = savedTail;
    final idx = _addName(nameExpr.value);
    _emitWith(LispOp.storeName, idx);
    _emit(LispOp.loadNil);
  }

  void _compileLambda(List<SExpr> elements) {
    if (elements.length < 3) {
      throw CompileError('lambda needs params and body');
    }
    final paramsExpr = elements[1];
    if (paramsExpr is! SList) {
      throw CompileError('lambda params must be a list');
    }
    final names = <String>[];
    for (final p in paramsExpr.children) {
      if (p is! SAtom || p.kind != AtomKind.symbol) {
        throw CompileError('lambda parameter must be a symbol');
      }
      names.add(p.value);
    }
    final bodyNodes = elements.sublist(2);
    final scope = <String, int>{};
    for (var i = 0; i < names.length; i++) {
      scope[names[i]] = i;
    }
    _scopes.add(scope);
    final savedTail = _tailPosition;
    final savedInFunc = _inFunction;
    final savedInstructions = List<Instruction>.of(_instructions);
    final savedConstants = List<Value>.of(_constants);
    final savedNames = List<String>.of(_names);
    _instructions.clear();
    _constants.clear();
    _names.clear();
    _inFunction = true;
    for (var i = 0; i < bodyNodes.length; i++) {
      _tailPosition = i == bodyNodes.length - 1;
      _compileSexpr(bodyNodes[i]);
      if (i != bodyNodes.length - 1) {
        _emit(LispOp.pop);
      }
    }
    _emit(LispOp.ret);
    // Param names become trailing string constants (extracted by
    // MAKE_CLOSURE), mirroring the reference convention exactly.
    for (final name in names) {
      _constants.add(ValueString(name));
    }
    final bodyCode = CodeObject(
        instructions: List<Instruction>.of(_instructions),
        constants: List<Value>.of(_constants),
        names: List<String>.of(_names));
    _instructions
      ..clear()
      ..addAll(savedInstructions);
    _constants
      ..clear()
      ..addAll(savedConstants);
    _names
      ..clear()
      ..addAll(savedNames);
    _tailPosition = savedTail;
    _inFunction = savedInFunc;
    _scopes.removeLast();
    final idx = _addConstant(ValueCode(bodyCode));
    _emitWith(LispOp.loadConst, idx);
    _emitWith(LispOp.makeClosure, names.length);
  }

  void _compileCond(List<SExpr> elements) {
    final clauses = elements.sublist(1);
    final endJumps = <int>[];
    for (final clause in clauses) {
      if (clause is! SList) {
        throw CompileError('cond clause must be a list');
      }
      final parts = clause.children;
      if (parts.length < 2) {
        throw CompileError('cond clause needs predicate and expression');
      }
      final predicate = parts.first;
      final expression = parts.last;
      final isElse = predicate is SAtom &&
          predicate.kind == AtomKind.symbol &&
          predicate.value == 't';
      if (isElse) {
        final savedTail = _tailPosition;
        _compileSexpr(expression);
        _tailPosition = savedTail;
      } else {
        var savedTail = _tailPosition;
        _tailPosition = false;
        _compileSexpr(predicate);
        _tailPosition = savedTail;
        final falseJump = _emitJump(LispOp.jumpIfFalse);
        savedTail = _tailPosition;
        _compileSexpr(expression);
        _tailPosition = savedTail;
        final endJump = _emitJump(LispOp.jump);
        endJumps.add(endJump);
        _patchJump(falseJump);
      }
    }
    var hasElse = false;
    if (clauses.isNotEmpty) {
      final last = clauses.last;
      if (last is SList &&
          last.children.isNotEmpty &&
          last.children.first is SAtom &&
          (last.children.first as SAtom).kind == AtomKind.symbol &&
          (last.children.first as SAtom).value == 't') {
        hasElse = true;
      }
    }
    if (clauses.isEmpty || !hasElse) {
      _emit(LispOp.loadNil);
    }
    for (final j in endJumps) {
      _patchJump(j);
    }
  }

  void _compileQuoteForm(List<SExpr> elements) {
    if (elements.length != 2) {
      throw CompileError('quote takes exactly 1 argument');
    }
    _compileQuotedDatum(elements[1]);
  }

  void _compileQuotedDatum(SExpr expr) {
    switch (expr) {
      case SAtom(kind: AtomKind.number, value: final value):
        final n = _parseI64StrictSilent(value);
        final idx = _addConstant(ValueInteger(n));
        _emitWith(LispOp.loadConst, idx);
      case SAtom(kind: AtomKind.string, value: final value):
        final s =
            value.length >= 2 && value.startsWith('"') && value.endsWith('"')
                ? value.substring(1, value.length - 1)
                : value;
        final idx = _addConstant(ValueString(s));
        _emitWith(LispOp.loadConst, idx);
      case SAtom(kind: AtomKind.symbol, value: final name):
        if (name == 'nil') {
          _emit(LispOp.loadNil);
        } else {
          final idx = _addConstant(ValueString(name));
          _emitWith(LispOp.makeSymbol, idx);
        }
      case SList(children: final elements):
        if (elements.isEmpty) {
          _emit(LispOp.loadNil);
        } else {
          _emit(LispOp.loadNil);
          for (final elem in elements.reversed) {
            _compileQuotedDatum(elem);
            _emit(LispOp.cons);
          }
        }
      case SDottedPair(elements: final elements, tail: final last):
        _compileQuotedDatum(last);
        for (final elem in elements.reversed) {
          _compileQuotedDatum(elem);
          _emit(LispOp.cons);
        }
      case SQuoted(inner: final inner):
        _compileQuotedDatum(inner);
    }
  }

  /// Quoted-number parsing reports "Invalid number in quote".
  int _parseI64StrictSilent(String value) {
    try {
      return _parseI64Strict(value);
    } on CompileError {
      throw CompileError('Invalid number in quote: $value');
    }
  }

  void _compileCons(List<SExpr> elements) {
    if (elements.length != 3) {
      throw CompileError('cons takes exactly 2 arguments');
    }
    final savedTail = _tailPosition;
    _tailPosition = false;
    _compileSexpr(elements[2]);
    _compileSexpr(elements[1]);
    _tailPosition = savedTail;
    _emit(LispOp.cons);
  }

  void _compileUnaryOp(List<SExpr> elements, LispOp opcode) {
    if (elements.length != 2) {
      throw CompileError(
          'Unary op expects 1 argument, got ${elements.length - 1}');
    }
    final savedTail = _tailPosition;
    _tailPosition = false;
    _compileSexpr(elements[1]);
    _tailPosition = savedTail;
    _emit(opcode);
  }

  void _compileBinaryOp(List<SExpr> elements, LispOp opcode) {
    if (elements.length != 3) {
      throw CompileError(
          'Binary op expects 2 arguments, got ${elements.length - 1}');
    }
    final savedTail = _tailPosition;
    _tailPosition = false;
    _compileSexpr(elements[1]);
    _compileSexpr(elements[2]);
    _tailPosition = savedTail;
    _emit(opcode);
  }

  void _compileCall(List<SExpr> elements) {
    final funcNode = elements.first;
    final argNodes = elements.sublist(1);
    final savedTail = _tailPosition;
    _tailPosition = false;
    for (final arg in argNodes) {
      _compileSexpr(arg);
    }
    _compileSexpr(funcNode);
    _tailPosition = savedTail;
    if (_tailPosition && _inFunction) {
      _emitWith(LispOp.tailCall, argNodes.length);
    } else {
      _emitWith(LispOp.callFunction, argNodes.length);
    }
  }
}

/// Compile Lisp source code into a [CodeObject].
CodeObject compile(String source) {
  List<SExpr> program;
  try {
    program = parseLisp(source);
  } on LispParseError catch (e) {
    throw CompileError('Parse error: ${e.message}');
  }
  return compileAst(program);
}

/// Compile a pre-parsed AST into a [CodeObject].
CodeObject compileAst(List<SExpr> program) {
  final compiler = Compiler();
  compiler._compileProgram(program);
  compiler._emit(LispOp.halt);
  return CodeObject(
      instructions: compiler._instructions,
      constants: compiler._constants,
      names: compiler._names);
}
