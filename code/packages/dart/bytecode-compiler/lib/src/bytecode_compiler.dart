/// Generic pluggable AST-to-bytecode compiler: register handlers per
/// AST rule name, then walk trees into VM bytecode.
library;

import 'package:coding_adventures_virtual_machine/virtual_machine.dart';

// ─── Section 1: AST types ─────────────────────────────────────────────

/// An AST node produced by a parser: a grammar rule plus its children.
final class ASTNode {
  ASTNode({required this.ruleName, required List<ASTChild> children})
      : children = List<ASTChild>.of(children);

  /// The grammar rule that produced this node (e.g. "assign", "if_stmt").
  final String ruleName;

  /// The child nodes and tokens that make up this construct.
  final List<ASTChild> children;

  @override
  bool operator ==(Object other) =>
      other is ASTNode &&
      other.ruleName == ruleName &&
      _childrenEqual(other.children, children);

  @override
  int get hashCode => Object.hash(ruleName, Object.hashAll(children));
}

bool _childrenEqual(List<ASTChild> a, List<ASTChild> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// A child of an AST node: either a sub-node or a terminal token.
sealed class ASTChild {
  const ASTChild();
}

/// A sub-node representing a nested syntactic construct.
final class NodeChild extends ASTChild {
  const NodeChild(this.node);

  final ASTNode node;

  @override
  bool operator ==(Object other) => other is NodeChild && other.node == node;

  @override
  int get hashCode => node.hashCode;
}

/// A terminal token from the source code.
final class TokenChild extends ASTChild {
  const TokenChild(this.token);

  final TokenNode token;

  @override
  bool operator ==(Object other) => other is TokenChild && other.token == token;

  @override
  int get hashCode => token.hashCode;
}

/// A terminal token — a single meaningful unit from the source code.
final class TokenNode {
  const TokenNode({required this.tokenType, required this.value});

  /// The category of this token (e.g. "IDENTIFIER", "INTEGER", "PLUS").
  final String tokenType;

  /// The actual text from the source code.
  final String value;

  @override
  bool operator ==(Object other) =>
      other is TokenNode &&
      other.tokenType == tokenType &&
      other.value == value;

  @override
  int get hashCode => Object.hash(tokenType, value);
}

// ─── Section 2: compile handler type ──────────────────────────────────

/// A compilation handler: emits bytecode for one AST [node] via [compiler].
typedef CompileHandler = void Function(GenericCompiler compiler, ASTNode node);

// ─── Section 3: compiler scope ────────────────────────────────────────

/// Compilation state for a single code unit (function, class body, module).
///
/// Constructed only by [GenericCompiler.enterScope], like the reference
/// (whose `CompilerScope::new` is private); tests read the public fields.
final class CompilerScope {
  CompilerScope._({
    required this.instructions,
    required this.constants,
    required this.names,
    required this.params,
    required this.locals,
  });

  /// Instructions emitted within this scope.
  final List<Instruction> instructions;

  /// Constants used within this scope.
  final List<Value> constants;

  /// Variable/function names used within this scope.
  final List<String> names;

  /// Parameter names (for function scopes).
  final List<String> params;

  /// Local variable names and their slot indices.
  final Map<String, int> locals;

  /// Converts this scope into a [CodeObject] for execution by the VM.
  CodeObject _toCodeObject() => CodeObject(
        instructions: instructions,
        constants: constants,
        names: names,
      );

  @override
  bool operator ==(Object other) =>
      other is CompilerScope &&
      _instructionsEqual(other.instructions, instructions) &&
      _valuesEqual(other.constants, constants) &&
      _stringsEqual(other.names, names) &&
      _stringsEqual(other.params, params) &&
      _localsEqual(other.locals, locals);

  @override
  int get hashCode => Object.hash(
        Object.hashAll(instructions),
        Object.hashAll(constants),
        Object.hashAll(names),
        Object.hashAll(params),
        Object.hashAllUnordered(
            locals.entries.map((e) => Object.hash(e.key, e.value))),
      );
}

bool _instructionsEqual(List<Instruction> a, List<Instruction> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _valuesEqual(List<Value> a, List<Value> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _stringsEqual(List<String> a, List<String> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _localsEqual(Map<String, int> a, Map<String, int> b) {
  if (a.length != b.length) return false;
  for (final key in a.keys) {
    if (a[key] != b[key]) return false;
  }
  return true;
}

// ─── Section 4: GenericCompiler ───────────────────────────────────────

/// A pluggable AST-to-bytecode compiler.
class GenericCompiler {
  /// Creates a new compiler with no registered handlers.
  GenericCompiler();

  /// Instructions emitted at the current (top-level) scope.
  final List<Instruction> instructions = [];

  /// Constants at the current scope level.
  final List<Value> constants = [];

  /// Names at the current scope level.
  final List<String> names = [];

  /// The current nested scope (if inside a function definition).
  CompilerScope? scope;

  /// The dispatch table: rule name -> compile handler.
  final Map<String, CompileHandler> _dispatch = {};

  /// Stack of saved scopes (for nested function definitions).
  final List<CompilerScope> _scopeStack = [];

  /// Registers a compile handler for an AST rule name.
  void registerRule(String ruleName, CompileHandler handler) {
    _dispatch[ruleName] = handler;
  }

  // ── Instruction emission ───────────────────────────────────────────

  /// Emits a bytecode instruction, returning its index.
  ///
  /// Inside a scope the instruction goes into the scope's list,
  /// otherwise into the top-level list.
  int emit(int opcode, [Operand? operand]) {
    final instructions =
        scope != null ? scope!.instructions : this.instructions;
    final idx = instructions.length;
    instructions.add(Instruction(opcode: opcode, operand: operand));
    return idx;
  }

  /// Emits a jump with a placeholder operand (`IndexOperand(0)`).
  ///
  /// The target is filled in later with [patchJump]. Returns the index
  /// of the jump instruction.
  int emitJump(int opcode) => emit(opcode, const IndexOperand(0));

  /// Patches a previously emitted jump with the actual target.
  ///
  /// A null [target] patches to the current offset (the next
  /// instruction to be emitted). An out-of-range [index] is silently
  /// ignored, like the reference's `get_mut` guard.
  void patchJump(int index, [int? target]) {
    final actualTarget = target ?? currentOffset();
    final instructions =
        scope != null ? scope!.instructions : this.instructions;
    if (index >= 0 && index < instructions.length) {
      instructions[index] = Instruction(
        opcode: instructions[index].opcode,
        operand: IndexOperand(actualTarget),
      );
    }
  }

  /// The current instruction offset (index of the next emission).
  int currentOffset() =>
      scope != null ? scope!.instructions.length : instructions.length;

  // ── Constants and names ────────────────────────────────────────────

  /// Adds a constant to the pool, returning its index. Values are NOT
  /// deduplicated: adding the same value twice yields two entries.
  int addConstant(Value value) {
    final constants = scope != null ? scope!.constants : this.constants;
    final idx = constants.length;
    constants.add(value);
    return idx;
  }

  /// Adds a name, returning its index. Existing names return their
  /// original index (linear scan, like the reference).
  int addName(String name) {
    final names = scope != null ? scope!.names : this.names;
    final existing = names.indexOf(name);
    if (existing >= 0) return existing;
    final idx = names.length;
    names.add(name);
    return idx;
  }

  // ── Scope management ───────────────────────────────────────────────

  /// Enters a new compilation scope (e.g. for a function body).
  ///
  /// Saves the current top-level state and starts fresh. Returns the
  /// new scope. Like the reference, this keeps only ONE active scope:
  /// entering a scope while another is active drops the outer one.
  CompilerScope enterScope([List<String>? params]) {
    final saved = CompilerScope._(
      instructions: List<Instruction>.of(instructions),
      constants: List<Value>.of(constants),
      names: List<String>.of(names),
      params: [],
      locals: {},
    );
    _scopeStack.add(saved);
    instructions.clear();
    constants.clear();
    names.clear();

    final locals = <String, int>{};
    final paramNames = <String>[];
    if (params != null) {
      for (final name in params) {
        locals[name] = locals.length;
        paramNames.add(name);
      }
    }
    final created = CompilerScope._(
      instructions: [],
      constants: [],
      names: [],
      params: paramNames,
      locals: locals,
    );
    scope = created;
    return created;
  }

  /// Exits the current scope, restoring the parent state.
  ///
  /// Throws a [StateError] when no scope is active.
  CompilerScope exitScope() {
    final active = scope;
    if (active == null) {
      throw StateError('Cannot exit scope: no active scope');
    }
    scope = null;
    if (_scopeStack.isNotEmpty) {
      final parent = _scopeStack.removeLast();
      instructions
        ..clear()
        ..addAll(parent.instructions);
      constants
        ..clear()
        ..addAll(parent.constants);
      names
        ..clear()
        ..addAll(parent.names);
    }
    return active;
  }

  /// Compiles [node] in a fresh scope, returning its [CodeObject].
  CodeObject compileNested(ASTNode node) {
    enterScope();
    _compileAstNode(node);
    final exited = exitScope();
    return exited._toCodeObject();
  }

  // ── AST traversal ──────────────────────────────────────────────────

  /// Compiles an [ASTChild]: nodes dispatch to handlers, tokens are a
  /// no-op (parent handlers read them directly).
  void compileNode(ASTChild child) {
    switch (child) {
      case NodeChild(:final node):
        _compileAstNode(node);
      case TokenChild(:final token):
        compileToken(token);
    }
  }

  /// Compiles a token. A no-op: tokens are handled by their parent
  /// node's handler, not compiled independently.
  void compileToken(TokenNode token) {}

  /// Compiles a node via its handler, or passes through to children
  /// when no handler is registered for the rule.
  void _compileAstNode(ASTNode node) {
    final handler = _dispatch[node.ruleName];
    if (handler != null) {
      handler(this, node);
    } else {
      for (final child in node.children) {
        compileNode(child);
      }
    }
  }

  // ── Main entry point ───────────────────────────────────────────────

  /// Compiles [ast] into a [CodeObject], optionally appending [haltOpcode].
  CodeObject compile(ASTNode ast, [int? haltOpcode]) {
    _compileAstNode(ast);
    if (haltOpcode != null) {
      emit(haltOpcode);
    }
    return CodeObject(
      instructions: instructions,
      constants: constants,
      names: names,
    );
  }
}
