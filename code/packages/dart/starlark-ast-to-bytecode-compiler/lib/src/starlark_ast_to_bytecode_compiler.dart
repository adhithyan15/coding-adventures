/// Starlark AST-to-bytecode rule handlers over the in-lane
/// [GenericCompiler]: each Starlark grammar rule compiles its node into
/// Starlark bytecode. Only [createStarlarkCompiler] is public, like the
/// reference.
library;

import 'dart:convert';

import 'package:coding_adventures_bytecode_compiler/bytecode_compiler.dart';
import 'package:coding_adventures_starlark_compiler/starlark_compiler.dart';
import 'package:coding_adventures_virtual_machine/virtual_machine.dart';

// ─── Section 1: Op bridge ─────────────────────────────────────────────

/// Converts a high-level [Op] to the u8 opcode the compiler and VM use.
int _op(Op o) => o.byteValue;

// ─── Section 2: helpers ───────────────────────────────────────────────

/// All [ASTNode] children of [node] (tokens filtered out).
List<ASTNode> _childNodes(ASTNode node) => [
      for (final c in node.children)
        if (c is NodeChild) c.node,
    ];

/// All [TokenNode] children of [node] (nodes filtered out).
List<TokenNode> _childTokens(ASTNode node) => [
      for (final c in node.children)
        if (c is TokenChild) c.token,
    ];

/// Whether any child token has the value [value].
bool _hasToken(ASTNode node, String value) =>
    node.children.any((c) => c is TokenChild && c.token.value == value);

/// Extracts a simple variable name by unwrapping single-child chains
/// down to a NAME token. Returns null for anything else.
String? _extractSimpleName(ASTNode node) {
  var currentChildren = node.children;
  while (true) {
    if (currentChildren.length != 1) return null;
    final first = currentChildren[0];
    if (first is TokenChild) {
      if (first.token.tokenType == 'NAME') return first.token.value;
      return null;
    }
    if (first is NodeChild) {
      currentChildren = first.node.children;
    }
  }
}

/// The binary operator -> opcode table.
Map<String, Op> _binaryOpTable() => binaryOpMap();

/// The comparison operator -> opcode table.
Map<String, Op> _compareOpTable() => compareOpMap();

/// The augmented assignment operator -> opcode table.
Map<String, Op> _augmentedAssignTable() => augmentedAssignMap();

/// Parses a string literal: strips quotes, interprets escapes.
///
/// Operates on the UTF-8 bytes exactly like the reference (which
/// pushes `byte as char`, so non-ASCII bytes become Latin-1 chars).
String _parseStringLiteral(String s) {
  final String inner;
  if (s.startsWith('"""') || s.startsWith("'''")) {
    inner = s.substring(3, s.length - 3);
  } else if (s.startsWith('"') || s.startsWith("'")) {
    inner = s.substring(1, s.length - 1);
  } else {
    inner = s;
  }
  final bytes = utf8.encode(inner);
  final result = StringBuffer();
  var i = 0;
  while (i < bytes.length) {
    if (bytes[i] == 0x5C && i + 1 < bytes.length) {
      switch (bytes[i + 1]) {
        case 0x6E: // n
          result.write('\n');
        case 0x74: // t
          result.write('\t');
        case 0x5C: // backslash
          result.write('\\');
        case 0x22: // "
          result.write('"');
        case 0x27: // '
          result.write("'");
        case 0x72: // r
          result.write('\r');
        case 0x30: // 0
          result.write('\x00');
        default:
          result.write('\\');
          result.writeCharCode(bytes[i + 1]);
      }
      i += 2;
    } else {
      result.writeCharCode(bytes[i]);
      i += 1;
    }
  }
  return result.toString();
}

/// Strips all leading/trailing [ch] (one char), like `trim_matches`.
String _trimMatches(String s, String ch) {
  var start = 0;
  var end = s.length;
  while (start < end && s[start] == ch) {
    start++;
  }
  while (end > start && s[end - 1] == ch) {
    end--;
  }
  return s.substring(start, end);
}

// ─── Section 3: compile target helpers ────────────────────────────────

/// Emits STORE instructions for an assignment [target] (simple names).
void _compileStoreTarget(GenericCompiler compiler, ASTNode target) {
  final name = _extractSimpleName(target);
  if (name != null) {
    final scope = compiler.scope;
    if (scope != null) {
      final slot = scope.locals[name];
      if (slot != null) {
        compiler.emit(_op(Op.storeLocal), IndexOperand(slot));
        return;
      }
    }
    final idx = compiler.addName(name);
    compiler.emit(_op(Op.storeName), IndexOperand(idx));
  }
  // Complex targets (subscript, attribute) would go here.
}

/// Emits LOAD instructions for an assignment [target] (augmented
/// assign reads the current value first).
void _compileLoadTarget(GenericCompiler compiler, ASTNode target) {
  final name = _extractSimpleName(target);
  if (name != null) {
    final scope = compiler.scope;
    if (scope != null) {
      final slot = scope.locals[name];
      if (slot != null) {
        compiler.emit(_op(Op.loadLocal), IndexOperand(slot));
        return;
      }
    }
    final idx = compiler.addName(name);
    compiler.emit(_op(Op.loadName), IndexOperand(idx));
    return;
  }
  // For complex targets, compile as an expression.
  compiler.compileNode(NodeChild(target));
}

// ─── Section 4: top-level structure ───────────────────────────────────

/// Compiles a Starlark file, skipping NEWLINE tokens.
void _compileFile(GenericCompiler compiler, ASTNode node) {
  for (final child in node.children) {
    if (child is NodeChild) {
      compiler.compileNode(child);
    }
    // Skip NEWLINE tokens.
  }
}

/// Compiles a simple statement line, skipping SEMICOLON/NEWLINE.
void _compileSimpleStmt(GenericCompiler compiler, ASTNode node) {
  for (final child in node.children) {
    if (child is NodeChild) {
      compiler.compileNode(child);
    }
    // Skip SEMICOLON and NEWLINE tokens.
  }
}

/// Compiles a suite, skipping NEWLINE/INDENT/DEDENT tokens.
void _compileSuite(GenericCompiler compiler, ASTNode node) {
  for (final child in node.children) {
    if (child is NodeChild) {
      compiler.compileNode(child);
    }
    // Skip NEWLINE, INDENT, DEDENT tokens.
  }
}

// ─── Section 5: simple statements ─────────────────────────────────────

/// Compiles assignment and expression statements.
void _compileAssignStmt(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);

  if (subNodes.length == 1) {
    // Case 1: expression statement — discard the result.
    compiler.compileNode(NodeChild(subNodes[0]));
    compiler.emit(_op(Op.pop));
    return;
  }

  // Cases 2-4: assignment.
  final lhs = subNodes[0];
  final rhs = subNodes[subNodes.length - 1];

  // Find the operator node (assign_op or augmented_assign_op).
  ASTNode? opNode;
  for (final n in subNodes) {
    if (n.ruleName == 'assign_op' || n.ruleName == 'augmented_assign_op') {
      opNode = n;
      break;
    }
  }

  if (opNode != null && opNode.ruleName == 'augmented_assign_op') {
    // Augmented assignment: x += expr
    final augMap = _augmentedAssignTable();
    String? opStr;
    if (opNode.children.isNotEmpty && opNode.children.first is TokenChild) {
      opStr = (opNode.children.first as TokenChild).token.value;
    }
    if (opStr != null) {
      // Load current value.
      _compileLoadTarget(compiler, lhs);
      // Compile RHS.
      compiler.compileNode(NodeChild(rhs));
      // Emit the arithmetic op.
      final arithOp = augMap[opStr];
      if (arithOp != null) {
        compiler.emit(_op(arithOp));
      }
      // Store back.
      _compileStoreTarget(compiler, lhs);
    }
    return;
  }

  // Simple assignment: compile RHS first.
  compiler.compileNode(NodeChild(rhs));

  // Check for tuple unpacking (multiple names on LHS).
  final lhsExprs = _childNodes(lhs);
  if (lhsExprs.length > 1) {
    // Tuple unpacking: a, b = ...
    compiler.emit(_op(Op.unpackSequence), IndexOperand(lhsExprs.length));
    for (final expr in lhsExprs) {
      _compileStoreTarget(compiler, expr);
    }
  } else {
    // Single assignment: x = ...
    _compileStoreTarget(compiler, lhs);
  }
}

/// Compiles a return statement (bare return pushes None first).
void _compileReturnStmt(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);
  if (subNodes.isNotEmpty) {
    compiler.compileNode(NodeChild(subNodes[0]));
  } else {
    compiler.emit(_op(Op.loadNone));
  }
  compiler.emit(_op(Op.return_));
}

/// Compiles break as a placeholder jump (patched by for_stmt).
void _compileBreakStmt(GenericCompiler compiler, ASTNode node) {
  compiler.emitJump(_op(Op.jump));
  // Note: In a full implementation, the for-loop handler would track
  // these jump indices for patching. For now, we emit the jump
  // and rely on the for_stmt handler's break tracking.
}

/// Compiles continue as a placeholder jump.
void _compileContinueStmt(GenericCompiler compiler, ASTNode node) {
  // Emit a placeholder jump -- in a full implementation, the for-loop
  // handler would set the continue target.
  compiler.emitJump(_op(Op.jump));
}

/// Compiles pass as a no-op.
void _compilePassStmt(GenericCompiler compiler, ASTNode node) {
  // No-op: nothing to emit.
}

/// Compiles a load statement.
void _compileLoadStmt(GenericCompiler compiler, ASTNode node) {
  final tokens = _childTokens(node);

  // Find the module path (first STRING token).
  String? modulePath;
  for (final t in tokens) {
    if (t.tokenType == 'STRING') {
      modulePath = _trimMatches(_trimMatches(t.value, '"'), "'");
      break;
    }
  }

  if (modulePath != null) {
    final path = modulePath;
    final moduleIdx = compiler.addName(path);
    compiler.emit(_op(Op.loadModule), IndexOperand(moduleIdx));

    // Process load_arg children.
    for (final child in node.children) {
      if (child is NodeChild && child.node.ruleName == 'load_arg') {
        _compileLoadArg(compiler, child.node);
      }
    }

    // Pop the module object.
    compiler.emit(_op(Op.pop));
  }
}

/// Compiles a single load argument.
void _compileLoadArg(GenericCompiler compiler, ASTNode node) {
  final tokens = _childTokens(node);

  if (_hasToken(node, '=')) {
    // alias = "symbol"
    String? alias;
    String? symbol;
    for (final t in tokens) {
      if (t.tokenType == 'NAME' && alias == null) {
        alias = t.value;
      }
      if (t.tokenType == 'STRING' && symbol == null) {
        symbol = _trimMatches(_trimMatches(t.value, '"'), "'");
      }
    }
    if (alias != null && symbol != null) {
      final symIdx = compiler.addName(symbol);
      compiler.emit(_op(Op.dup));
      compiler.emit(_op(Op.importFrom), IndexOperand(symIdx));
      final aliasIdx = compiler.addName(alias);
      compiler.emit(_op(Op.storeName), IndexOperand(aliasIdx));
    }
  } else {
    // "symbol" -> import with original name
    for (final t in tokens) {
      if (t.tokenType == 'STRING') {
        final symbol = _trimMatches(_trimMatches(t.value, '"'), "'");
        final symIdx = compiler.addName(symbol);
        compiler.emit(_op(Op.dup));
        compiler.emit(_op(Op.importFrom), IndexOperand(symIdx));
        compiler.emit(_op(Op.storeName), IndexOperand(symIdx));
        break;
      }
    }
  }
}

// ─── Section 6: compound statements ───────────────────────────────────

/// Compiles an if/elif/else statement.
///
/// Faithful quirk: like the reference, an `if`/`elif` condition with
/// no following suite never advances the scan (the reference hangs
/// the same way). Real parser output always pairs conditions with
/// suites, so only hand-built malformed ASTs trigger this.
void _compileIfStmt(GenericCompiler compiler, ASTNode node) {
  // Collect (condition, suite) pairs, plus optional else suite.
  final sections = <(ASTNode?, ASTNode)>[];
  final children = node.children;
  var i = 0;

  while (i < children.length) {
    final child = children[i];
    if (child is TokenChild &&
        (child.token.value == 'if' || child.token.value == 'elif')) {
      // Next child is the condition, then find the suite.
      if (i + 1 < children.length && children[i + 1] is NodeChild) {
        final cond = (children[i + 1] as NodeChild).node;
        ASTNode? suite;
        for (var j = i + 2; j < children.length; j++) {
          final c = children[j];
          if (c is NodeChild && c.node.ruleName == 'suite') {
            suite = c.node;
            i = j + 1;
            break;
          }
        }
        if (suite != null) {
          sections.add((cond, suite));
        }
      } else {
        i += 1;
      }
    } else if (child is TokenChild && child.token.value == 'else') {
      for (var j = i + 1; j < children.length; j++) {
        final c = children[j];
        if (c is NodeChild && c.node.ruleName == 'suite') {
          sections.add((null, c.node));
          break;
        }
      }
      break;
    } else {
      i += 1;
    }
  }

  // Compile: condition -> JUMP_IF_FALSE -> body -> JUMP -> end
  final endJumps = <int>[];

  for (final section in sections) {
    final condition = section.$1;
    final suite = section.$2;
    if (condition != null) {
      compiler.compileNode(NodeChild(condition));
      final falseJump = compiler.emitJump(_op(Op.jumpIfFalse));
      _compileSuite(compiler, suite);
      final endJump = compiler.emitJump(_op(Op.jump));
      endJumps.add(endJump);
      compiler.patchJump(falseJump);
    } else {
      // Else branch -- no condition.
      _compileSuite(compiler, suite);
    }
  }

  // Patch all end-jumps to point here.
  for (final j in endJumps) {
    compiler.patchJump(j);
  }
}

/// Compiles a for loop.
void _compileForStmt(GenericCompiler compiler, ASTNode node) {
  ASTNode? loopVarsNode;
  ASTNode? iterableNode;
  ASTNode? suiteNode;
  var foundIn = false;

  for (final child in node.children) {
    if (child is TokenChild && child.token.value == 'in') {
      foundIn = true;
    } else if (child is NodeChild) {
      final n = child.node;
      if (n.ruleName == 'loop_vars' && !foundIn) {
        loopVarsNode = n;
      } else if (n.ruleName == 'suite') {
        suiteNode = n;
      } else if (foundIn && iterableNode == null) {
        iterableNode = n;
      }
    }
  }

  final loopVars = loopVarsNode;
  final iterable = iterableNode;
  final suite = suiteNode;
  if (loopVars == null) {
    throw StateError('for-loop must have loop_vars');
  }
  if (iterable == null) {
    throw StateError('for-loop must have iterable');
  }
  if (suite == null) {
    throw StateError('for-loop must have suite');
  }

  // Compile the iterable and get its iterator.
  compiler.compileNode(NodeChild(iterable));
  compiler.emit(_op(Op.getIter));

  // loop_top: FOR_ITER -> loop_end
  final loopTop = compiler.currentOffset();
  final forIterJump = compiler.emitJump(_op(Op.forIter));

  // Store loop variable(s).
  _compileLoopVarsStore(compiler, loopVars);

  // Compile body.
  _compileSuite(compiler, suite);

  // Jump back to top.
  compiler.emit(_op(Op.jump), IndexOperand(loopTop));

  // loop_end: patch FOR_ITER to jump here.
  compiler.patchJump(forIterJump);
}

/// Stores loop variables after FOR_ITER pushes the next value.
void _compileLoopVarsStore(GenericCompiler compiler, ASTNode node) {
  final names = <TokenNode>[];
  for (final child in node.children) {
    if (child is TokenChild && child.token.tokenType == 'NAME') {
      names.add(child.token);
    }
  }

  if (names.length > 1) {
    compiler.emit(_op(Op.unpackSequence), IndexOperand(names.length));
  }

  for (final nameToken in names) {
    final scope = compiler.scope;
    if (scope != null) {
      final slot = scope.locals[nameToken.value];
      if (slot != null) {
        compiler.emit(_op(Op.storeLocal), IndexOperand(slot));
        continue;
      }
    }
    final idx = compiler.addName(nameToken.value);
    compiler.emit(_op(Op.storeName), IndexOperand(idx));
  }
}

/// Compiles a function definition.
void _compileDefStmt(GenericCompiler compiler, ASTNode node) {
  String? funcName;
  ASTNode? paramsNode;
  ASTNode? suiteNode;

  for (final child in node.children) {
    if (child is TokenChild &&
        child.token.tokenType == 'NAME' &&
        funcName == null) {
      funcName = child.token.value;
    } else if (child is NodeChild && child.node.ruleName == 'parameters') {
      paramsNode = child.node;
    } else if (child is NodeChild && child.node.ruleName == 'suite') {
      suiteNode = child.node;
    }
  }

  final name = funcName;
  final suite = suiteNode;
  if (name == null) {
    throw StateError('def must have a name');
  }
  if (suite == null) {
    throw StateError('def must have a suite');
  }

  // Parse parameters.
  final paramNames = <String>[];
  var defaultCount = 0;
  var hasVarargs = false;
  var hasKwargs = false;

  final params = paramsNode;
  if (params != null) {
    for (final child in params.children) {
      if (child is NodeChild && child.node.ruleName == 'parameter') {
        final info = _parseParameter(compiler, child.node);
        if (info.kind == 'varargs') {
          hasVarargs = true;
          paramNames.add('*${info.name}');
        } else if (info.kind == 'kwargs') {
          hasKwargs = true;
          paramNames.add('**${info.name}');
        } else {
          paramNames.add(info.name);
          if (info.hasDefault) {
            defaultCount += 1;
          }
        }
      }
    }
  }

  // Clean param names (strip * and **).
  final cleanParams = [
    for (final n in paramNames) _stripStars(n),
  ];

  // Enter a new scope for the function body.
  compiler.enterScope(cleanParams);

  // Compile the function body in the new scope.
  _compileSuite(compiler, suite);

  // Ensure the function returns None if no explicit return.
  compiler.emit(_op(Op.loadNone));
  compiler.emit(_op(Op.return_));

  // Exit scope and build the CodeObject from its public fields.
  final scope = compiler.exitScope();
  final bodyCode = CodeObject(
    instructions: scope.instructions,
    constants: scope.constants,
    names: scope.names,
  );

  // Push param names tuple as a constant.
  final paramNamesIdx = compiler.addConstant(StrValue(cleanParams.join(',')));
  compiler.emit(_op(Op.loadConst), IndexOperand(paramNamesIdx));

  // Push the body CodeObject as a constant.
  final codeIdx = compiler.addConstant(CodeValue(bodyCode));
  compiler.emit(_op(Op.loadConst), IndexOperand(codeIdx));

  // Emit MAKE_FUNCTION with flags.
  var flags = 0x08; // Always include param names (bit 3).
  if (defaultCount > 0) {
    flags |= 0x01;
  }
  if (hasVarargs) {
    flags |= 0x02;
  }
  if (hasKwargs) {
    flags |= 0x04;
  }
  compiler.emit(_op(Op.makeFunction), IndexOperand(flags));

  // Store as a named function.
  final nameIdx = compiler.addName(name);
  compiler.emit(_op(Op.storeName), IndexOperand(nameIdx));
}

/// Strips leading `*` characters (varargs/kwargs markers).
String _stripStars(String n) {
  var i = 0;
  while (i < n.length && n[i] == '*') {
    i++;
  }
  return n.substring(i);
}

/// Parsed parameter information.
class _ParamInfo {
  const _ParamInfo(
      {required this.name, required this.kind, required this.hasDefault});

  final String name;
  final String kind;
  final bool hasDefault;
}

/// Parses a parameter node into its components.
_ParamInfo _parseParameter(GenericCompiler compiler, ASTNode node) {
  final tokens = _childTokens(node);
  final subNodes = _childNodes(node);

  if (_hasToken(node, '**')) {
    final name = _firstName(tokens);
    return _ParamInfo(name: name, kind: 'kwargs', hasDefault: false);
  } else if (_hasToken(node, '*')) {
    final name = _firstName(tokens);
    return _ParamInfo(name: name, kind: 'varargs', hasDefault: false);
  } else if (_hasToken(node, '=')) {
    final name = _firstName(tokens);
    // Compile the default value.
    if (subNodes.isNotEmpty) {
      compiler.compileNode(NodeChild(subNodes.first));
    }
    return _ParamInfo(name: name, kind: 'default', hasDefault: true);
  } else {
    final name = tokens.isEmpty ? '' : tokens.first.value;
    return _ParamInfo(name: name, kind: 'positional', hasDefault: false);
  }
}

/// The first NAME token value, or '' when absent.
String _firstName(List<TokenNode> tokens) {
  for (final t in tokens) {
    if (t.tokenType == 'NAME') return t.value;
  }
  return '';
}

// ─── Section 7: expressions ───────────────────────────────────────────

/// Compiles an expression (possibly a ternary if/else).
void _compileExpression(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);

  if (subNodes.length == 1) {
    compiler.compileNode(NodeChild(subNodes[0]));
    return;
  }

  // Check for ternary: value "if" condition "else" value.
  if (_hasToken(node, 'if') &&
      _hasToken(node, 'else') &&
      subNodes.length >= 3) {
    final valueTrue = subNodes[0];
    final condition = subNodes[1];
    final valueFalse = subNodes[2];

    compiler.compileNode(NodeChild(condition));
    final falseJump = compiler.emitJump(_op(Op.jumpIfFalse));
    compiler.compileNode(NodeChild(valueTrue));
    final endJump = compiler.emitJump(_op(Op.jump));
    compiler.patchJump(falseJump);
    compiler.compileNode(NodeChild(valueFalse));
    compiler.patchJump(endJump);
  } else {
    compiler.compileNode(NodeChild(subNodes[0]));
  }
}

/// Compiles an expression list (possible tuple creation).
void _compileExpressionList(GenericCompiler compiler, ASTNode node) {
  final exprs = _childNodes(node);

  if (exprs.length == 1) {
    if (_hasToken(node, ',')) {
      compiler.compileNode(NodeChild(exprs[0]));
      compiler.emit(_op(Op.buildTuple), const IndexOperand(1));
    } else {
      compiler.compileNode(NodeChild(exprs[0]));
    }
  } else {
    for (final expr in exprs) {
      compiler.compileNode(NodeChild(expr));
    }
    compiler.emit(_op(Op.buildTuple), IndexOperand(exprs.length));
  }
}

/// Compiles a boolean OR with short-circuit evaluation.
void _compileOrExpr(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);

  if (subNodes.length == 1) {
    compiler.compileNode(NodeChild(subNodes[0]));
    return;
  }

  compiler.compileNode(NodeChild(subNodes[0]));

  final endJumps = <int>[];
  for (var k = 1; k < subNodes.length; k++) {
    final jump = compiler.emitJump(_op(Op.jumpIfTrueOrPop));
    endJumps.add(jump);
    compiler.compileNode(NodeChild(subNodes[k]));
  }

  for (final j in endJumps) {
    compiler.patchJump(j);
  }
}

/// Compiles a boolean AND with short-circuit evaluation.
void _compileAndExpr(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);

  if (subNodes.length == 1) {
    compiler.compileNode(NodeChild(subNodes[0]));
    return;
  }

  compiler.compileNode(NodeChild(subNodes[0]));

  final endJumps = <int>[];
  for (var k = 1; k < subNodes.length; k++) {
    final jump = compiler.emitJump(_op(Op.jumpIfFalseOrPop));
    endJumps.add(jump);
    compiler.compileNode(NodeChild(subNodes[k]));
  }

  for (final j in endJumps) {
    compiler.patchJump(j);
  }
}

/// Compiles a boolean NOT expression.
void _compileNotExpr(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);
  if (_hasToken(node, 'not')) {
    if (subNodes.isNotEmpty) {
      compiler.compileNode(NodeChild(subNodes[0]));
    }
    compiler.emit(_op(Op.not_));
  } else if (subNodes.isNotEmpty) {
    compiler.compileNode(NodeChild(subNodes[0]));
  }
}

/// Compiles a comparison expression.
void _compileComparison(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);

  if (subNodes.length == 1) {
    compiler.compileNode(NodeChild(subNodes[0]));
    return;
  }

  final cmpMap = _compareOpTable();

  // Separate operands and operator nodes.
  final operands = <ASTNode>[];
  final operators = <ASTNode>[];
  for (final sn in subNodes) {
    if (sn.ruleName == 'comp_op') {
      operators.add(sn);
    } else {
      operands.add(sn);
    }
  }

  // Compile first operand.
  compiler.compileNode(NodeChild(operands[0]));

  for (var i = 0; i < operators.length; i++) {
    compiler.compileNode(NodeChild(operands[i + 1]));
    final opStr = _extractCompOp(operators[i]);
    final cmpOp = cmpMap[opStr];
    if (cmpOp != null) {
      compiler.emit(_op(cmpOp));
    }
  }
}

/// Extracts the comparison operator string from a comp_op node.
String _extractCompOp(ASTNode node) {
  final tokens = _childTokens(node);
  if (tokens.length == 2 &&
      tokens[0].value == 'not' &&
      tokens[1].value == 'in') {
    return 'not in';
  }
  if (tokens.isNotEmpty) {
    return tokens.first.value;
  }
  return '';
}

/// Compiles a binary operation (arith, term, shift, bitwise_*).
void _compileBinaryOp(GenericCompiler compiler, ASTNode node) {
  final binMap = _binaryOpTable();
  final children = node.children;

  // First child is always an operand.
  compiler.compileNode(children[0]);

  // Process pairs: (operator_token, operand).
  var i = 1;
  while (i < children.length) {
    final child = children[i];
    if (child is TokenChild) {
      if (i + 1 < children.length) {
        compiler.compileNode(children[i + 1]);
        final binOp = binMap[child.token.value];
        if (binOp != null) {
          compiler.emit(_op(binOp));
        }
        i += 2;
      } else {
        i += 1;
      }
    } else {
      compiler.compileNode(children[i]);
      i += 1;
    }
  }
}

/// Compiles a unary factor expression.
void _compileFactor(GenericCompiler compiler, ASTNode node) {
  final children = node.children;

  if (children.length == 2) {
    final first = children[0];
    if (first is TokenChild) {
      compiler.compileNode(children[1]);
      switch (first.token.value) {
        case '-':
          compiler.emit(_op(Op.negate));
        case '~':
          compiler.emit(_op(Op.bitNot));
        default:
          break; // unary + is a no-op
      }
      return;
    }
  }

  // Both the single-child and multi-child cases compile only the
  // first child (the reference collapsed the redundant branch while
  // preserving exact behavior; the multi-child case may be
  // unfinished -- flagged for follow-up there too).
  compiler.compileNode(children[0]);
}

/// Compiles an exponentiation expression.
void _compilePower(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);

  if (subNodes.length == 1) {
    compiler.compileNode(NodeChild(subNodes[0]));
    return;
  }

  // a ** b
  compiler.compileNode(NodeChild(subNodes[0]));
  compiler.compileNode(NodeChild(subNodes[1]));
  compiler.emit(_op(Op.power));
}

// ─── Section 8: primary expressions ───────────────────────────────────

/// Compiles a primary expression (atom with suffixes).
void _compilePrimary(GenericCompiler compiler, ASTNode node) {
  final children = node.children;

  // Compile the atom (first child).
  compiler.compileNode(children[0]);

  // Apply each suffix.
  for (var k = 1; k < children.length; k++) {
    final child = children[k];
    if (child is NodeChild && child.node.ruleName == 'suffix') {
      _compileSuffix(compiler, child.node);
    }
  }
}

/// Compiles a single suffix (attribute, subscript, or call).
void _compileSuffix(GenericCompiler compiler, ASTNode node) {
  if (_hasToken(node, '.')) {
    // Attribute access: obj.attr
    for (final child in node.children) {
      if (child is TokenChild && child.token.tokenType == 'NAME') {
        final attrIdx = compiler.addName(child.token.value);
        compiler.emit(_op(Op.loadAttr), IndexOperand(attrIdx));
        break;
      }
    }
  } else if (_hasToken(node, '[')) {
    // Subscript/slice
    ASTNode? subscript;
    for (final child in node.children) {
      if (child is NodeChild && child.node.ruleName == 'subscript') {
        subscript = child.node;
        break;
      }
    }
    if (subscript != null) {
      _compileSubscript(compiler, subscript);
    } else {
      // Simple subscript with expression
      for (final child in node.children) {
        if (child is NodeChild) {
          compiler.compileNode(NodeChild(child.node));
          compiler.emit(_op(Op.loadSubscript));
          break;
        }
      }
    }
  } else if (_hasToken(node, '(')) {
    // Function call
    ASTNode? args;
    for (final child in node.children) {
      if (child is NodeChild && child.node.ruleName == 'arguments') {
        args = child.node;
        break;
      }
    }
    if (args != null) {
      final result = _compileArguments(compiler, args);
      final argc = result.$1;
      final hasKw = result.$2;
      if (hasKw) {
        compiler.emit(_op(Op.callFunctionKw), IndexOperand(argc));
      } else {
        compiler.emit(_op(Op.callFunction), IndexOperand(argc));
      }
    } else {
      compiler.emit(_op(Op.callFunction), const IndexOperand(0));
    }
  }
}

/// Compiles a subscript expression.
void _compileSubscript(GenericCompiler compiler, ASTNode node) {
  if (_hasToken(node, ':')) {
    // Slice: [start:stop:step]
    final parts = <ASTNode?>[];
    var currentExprs = <ASTNode>[];

    for (final child in node.children) {
      if (child is TokenChild && child.token.value == ':') {
        parts.add(currentExprs.isEmpty ? null : currentExprs.first);
        currentExprs = <ASTNode>[];
      } else if (child is NodeChild) {
        currentExprs.add(child.node);
      }
    }
    // Last part.
    parts.add(currentExprs.isEmpty ? null : currentExprs.first);

    // Pad to 3 elements.
    while (parts.length < 3) {
      parts.add(null);
    }

    // Compile each part, using LOAD_NONE for missing.
    var flags = 0;
    for (var i = 0; i < 3; i++) {
      final part = parts[i];
      if (part != null) {
        compiler.compileNode(NodeChild(part));
        flags |= 1 << i;
      } else {
        compiler.emit(_op(Op.loadNone));
      }
    }

    compiler.emit(_op(Op.loadSlice), IndexOperand(flags));
  } else {
    // Simple index.
    final subNodes = _childNodes(node);
    if (subNodes.isNotEmpty) {
      compiler.compileNode(NodeChild(subNodes.first));
      compiler.emit(_op(Op.loadSubscript));
    }
  }
}

/// Compiles function call arguments. Returns (argCount, hasKw).
(int, bool) _compileArguments(GenericCompiler compiler, ASTNode node) {
  final argNodes = <ASTNode>[];
  for (final child in node.children) {
    if (child is NodeChild && child.node.ruleName == 'argument') {
      argNodes.add(child.node);
    }
  }

  var argc = 0;
  var hasKw = false;
  final kwNames = <String>[];

  for (final arg in argNodes) {
    final kwName = _compileArgument(compiler, arg);
    if (kwName != null) {
      hasKw = true;
      kwNames.add(kwName);
    }
    argc += 1;
  }

  // If keyword args, push names tuple.
  if (hasKw) {
    final kwIdx = compiler.addConstant(StrValue(kwNames.join(',')));
    compiler.emit(_op(Op.loadConst), IndexOperand(kwIdx));
  }

  return (argc, hasKw);
}

/// Compiles a single argument. Returns the keyword name, if any.
String? _compileArgument(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);

  if (_hasToken(node, '**')) {
    // **kwargs unpacking
    if (subNodes.isNotEmpty) {
      compiler.compileNode(NodeChild(subNodes.first));
    }
    return null;
  } else if (_hasToken(node, '*')) {
    // *args unpacking
    if (subNodes.isNotEmpty) {
      compiler.compileNode(NodeChild(subNodes.first));
    }
    return null;
  } else if (_hasToken(node, '=')) {
    // Keyword argument: name=value
    final tokens = _childTokens(node);
    String? name;
    for (final t in tokens) {
      if (t.tokenType == 'NAME') {
        name = t.value;
        break;
      }
    }
    if (subNodes.isNotEmpty) {
      compiler.compileNode(NodeChild(subNodes.first));
    }
    return name;
  } else {
    // Positional argument
    if (subNodes.isNotEmpty) {
      compiler.compileNode(NodeChild(subNodes.first));
    } else {
      // Token-based expression
      for (final child in node.children) {
        if (child is TokenChild) {
          compiler.compileNode(child);
          break;
        }
      }
    }
    return null;
  }
}

// ─── Section 9: atoms ─────────────────────────────────────────────────

/// Compiles an atom -- the leaf-level expression.
void _compileAtom(GenericCompiler compiler, ASTNode node) {
  final children = node.children;

  if (children.length == 1) {
    final first = children[0];
    if (first is TokenChild) {
      final t = first.token;
      switch (t.tokenType) {
        case 'INT':
          final value = int.tryParse(t.value) ?? 0;
          final idx = compiler.addConstant(IntValue(value));
          compiler.emit(_op(Op.loadConst), IndexOperand(idx));
        case 'FLOAT':
          final value = double.tryParse(t.value) ?? 0.0;
          final idx = compiler.addConstant(FloatValue(value));
          compiler.emit(_op(Op.loadConst), IndexOperand(idx));
        case 'STRING':
          final value = _parseStringLiteral(t.value);
          final idx = compiler.addConstant(StrValue(value));
          compiler.emit(_op(Op.loadConst), IndexOperand(idx));
        case 'NAME':
          switch (t.value) {
            case 'True':
              compiler.emit(_op(Op.loadTrue));
            case 'False':
              compiler.emit(_op(Op.loadFalse));
            case 'None':
              compiler.emit(_op(Op.loadNone));
            default:
              // Variable reference
              final scope = compiler.scope;
              if (scope != null) {
                final slot = scope.locals[t.value];
                if (slot != null) {
                  compiler.emit(_op(Op.loadLocal), IndexOperand(slot));
                  return;
                }
              }
              final idx = compiler.addName(t.value);
              compiler.emit(_op(Op.loadName), IndexOperand(idx));
          }
        default:
          // Check for keyword literals by value.
          switch (t.value) {
            case 'True':
              compiler.emit(_op(Op.loadTrue));
            case 'False':
              compiler.emit(_op(Op.loadFalse));
            case 'None':
              compiler.emit(_op(Op.loadNone));
            default:
              break; // Unknown token type.
          }
      }
    } else if (first is NodeChild) {
      // list_expr, dict_expr, or paren_expr
      compiler.compileNode(children[0]);
    }
  } else if (children.length >= 2) {
    // Adjacent string concatenation: "hello" "world"
    var allStrings = true;
    for (final c in children) {
      if (c is! TokenChild || c.token.tokenType != 'STRING') {
        allStrings = false;
        break;
      }
    }

    if (allStrings) {
      final sb = StringBuffer();
      for (final c in children) {
        sb.write(_parseStringLiteral((c as TokenChild).token.value));
      }
      final idx = compiler.addConstant(StrValue(sb.toString()));
      compiler.emit(_op(Op.loadConst), IndexOperand(idx));
    } else {
      for (final c in children) {
        if (c is NodeChild) {
          compiler.compileNode(c);
        }
      }
    }
  }
}

// ─── Section 10: collection literals ──────────────────────────────────

/// Compiles a list literal or list comprehension.
void _compileListExpr(GenericCompiler compiler, ASTNode node) {
  ASTNode? body;
  for (final child in node.children) {
    if (child is NodeChild && child.node.ruleName == 'list_body') {
      body = child.node;
      break;
    }
  }

  if (body == null) {
    compiler.emit(_op(Op.buildList), const IndexOperand(0));
    return;
  }

  _compileListBody(compiler, body);
}

/// Compiles list body -- literal elements or comprehension.
void _compileListBody(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);
  final hasComp = subNodes.any((sn) => sn.ruleName == 'comp_clause');

  if (hasComp) {
    _compileListComprehension(compiler, node);
  } else {
    final exprs = [
      for (final sn in subNodes)
        if (sn.ruleName != 'comp_clause') sn,
    ];
    for (final expr in exprs) {
      compiler.compileNode(NodeChild(expr));
    }
    compiler.emit(_op(Op.buildList), IndexOperand(exprs.length));
  }
}

/// Compiles a list comprehension.
void _compileListComprehension(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);
  final exprNode = subNodes[0];
  ASTNode? compClause;
  for (final sn in subNodes) {
    if (sn.ruleName == 'comp_clause') {
      compClause = sn;
      break;
    }
  }
  // Both callers only reach here when a comp_clause child exists
  // (they check `hasComp` first), so this is provably non-null --
  // the reference's `expect` is dead for the same reason.
  // coverage:ignore-start
  if (compClause == null) {
    throw StateError('comprehension must have comp_clause');
  }
  // coverage:ignore-end

  // Create empty list.
  compiler.emit(_op(Op.buildList), const IndexOperand(0));

  // Compile the comprehension clause(s).
  _compileCompClause(compiler, compClause, exprNode, true);
}

/// Compiles comprehension for/if clauses.
void _compileCompClause(
    GenericCompiler compiler, ASTNode node, ASTNode exprNode, bool isList) {
  final subNodes = _childNodes(node);
  if (subNodes.isEmpty || subNodes[0].ruleName != 'comp_for') {
    return;
  }
  _compileCompFor(compiler, subNodes, 0, exprNode, isList);
}

/// Compiles a single for clause in a comprehension, with nesting.
void _compileCompFor(GenericCompiler compiler, List<ASTNode> clauses,
    int clauseIdx, ASTNode exprNode, bool isList) {
  if (clauseIdx >= clauses.length) {
    // Base case: compile the expression and append/set.
    compiler.compileNode(NodeChild(exprNode));
    if (isList) {
      compiler.emit(_op(Op.listAppend));
    } else {
      compiler.emit(_op(Op.dictSet));
    }
    return;
  }

  final clause = clauses[clauseIdx];

  if (clause.ruleName == 'comp_for') {
    ASTNode? loopVarsNode;
    ASTNode? iterableNode;
    var foundIn = false;

    for (final child in clause.children) {
      if (child is TokenChild && child.token.value == 'in') {
        foundIn = true;
      } else if (child is NodeChild) {
        if (!foundIn) {
          loopVarsNode = child.node;
        } else {
          iterableNode = child.node;
        }
      }
    }

    final loopVars = loopVarsNode;
    final iterable = iterableNode;
    if (loopVars != null && iterable != null) {
      compiler.compileNode(NodeChild(iterable));
      compiler.emit(_op(Op.getIter));
      final loopTop = compiler.currentOffset();
      final forIterJump = compiler.emitJump(_op(Op.forIter));
      _compileLoopVarsStore(compiler, loopVars);

      _compileCompFor(compiler, clauses, clauseIdx + 1, exprNode, isList);

      compiler.emit(_op(Op.jump), IndexOperand(loopTop));
      compiler.patchJump(forIterJump);
    }
  } else if (clause.ruleName == 'comp_if') {
    final subNodes = _childNodes(clause);
    if (subNodes.isNotEmpty) {
      compiler.compileNode(NodeChild(subNodes.first));
      final skipJump = compiler.emitJump(_op(Op.jumpIfFalse));
      _compileCompFor(compiler, clauses, clauseIdx + 1, exprNode, isList);
      compiler.patchJump(skipJump);
    } else {
      _compileCompFor(compiler, clauses, clauseIdx + 1, exprNode, isList);
    }
  }
}

/// Compiles a dict literal or dict comprehension.
void _compileDictExpr(GenericCompiler compiler, ASTNode node) {
  ASTNode? body;
  for (final child in node.children) {
    if (child is NodeChild && child.node.ruleName == 'dict_body') {
      body = child.node;
      break;
    }
  }

  if (body == null) {
    compiler.emit(_op(Op.buildDict), const IndexOperand(0));
    return;
  }

  _compileDictBody(compiler, body);
}

/// Compiles dict body -- literal entries or comprehension.
void _compileDictBody(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);
  final hasComp = subNodes.any((sn) => sn.ruleName == 'comp_clause');

  if (hasComp) {
    _compileDictComprehension(compiler, node);
  } else {
    final entries = [
      for (final sn in subNodes)
        if (sn.ruleName == 'dict_entry') sn,
    ];
    for (final entry in entries) {
      _compileDictEntry(compiler, entry);
    }
    compiler.emit(_op(Op.buildDict), IndexOperand(entries.length));
  }
}

/// Compiles a single dict entry (key: value).
void _compileDictEntry(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);
  if (subNodes.length >= 2) {
    compiler.compileNode(NodeChild(subNodes[0]));
    compiler.compileNode(NodeChild(subNodes[1]));
  }
}

/// Compiles a dict comprehension.
void _compileDictComprehension(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);
  ASTNode? entryNode;
  ASTNode? compClause;
  for (final sn in subNodes) {
    if (sn.ruleName == 'dict_entry' && entryNode == null) {
      entryNode = sn;
    }
    if (sn.ruleName == 'comp_clause' && compClause == null) {
      compClause = sn;
    }
  }
  if (entryNode == null) {
    throw StateError('dict comprehension needs dict_entry');
  }
  // The only caller only reaches here when a comp_clause child
  // exists (it checks `hasComp` first), so this is provably
  // non-null -- the reference's `expect` is dead for the same reason.
  // coverage:ignore-start
  if (compClause == null) {
    throw StateError('dict comprehension needs comp_clause');
  }
  // coverage:ignore-end

  compiler.emit(_op(Op.buildDict), const IndexOperand(0));
  _compileCompClause(compiler, compClause, entryNode, false);
}

/// Compiles a parenthesized expression or tuple.
void _compileParenExpr(GenericCompiler compiler, ASTNode node) {
  ASTNode? body;
  for (final child in node.children) {
    if (child is NodeChild && child.node.ruleName == 'paren_body') {
      body = child.node;
      break;
    }
  }

  if (body == null) {
    compiler.emit(_op(Op.buildTuple), const IndexOperand(0));
    return;
  }

  _compileParenBody(compiler, body);
}

/// Compiles parenthesized expression body.
void _compileParenBody(GenericCompiler compiler, ASTNode node) {
  final subNodes = _childNodes(node);
  final hasComp = subNodes.any((sn) => sn.ruleName == 'comp_clause');

  if (hasComp) {
    _compileListComprehension(compiler, node);
    return;
  }

  if (_hasToken(node, ',')) {
    final exprs = [
      for (final sn in subNodes)
        if (sn.ruleName != 'comp_clause') sn,
    ];
    for (final expr in exprs) {
      compiler.compileNode(NodeChild(expr));
    }
    compiler.emit(_op(Op.buildTuple), IndexOperand(exprs.length));
  } else if (subNodes.isNotEmpty) {
    compiler.compileNode(NodeChild(subNodes[0]));
  }
}

// ─── Section 11: lambda ───────────────────────────────────────────────

/// Compiles a lambda expression.
void _compileLambdaExpr(GenericCompiler compiler, ASTNode node) {
  ASTNode? paramsNode;
  ASTNode? bodyNode;

  for (final child in node.children) {
    if (child is NodeChild && child.node.ruleName == 'lambda_params') {
      paramsNode = child.node;
    } else if (child is NodeChild &&
        bodyNode == null &&
        child.node.ruleName != 'lambda_params') {
      bodyNode = child.node;
    }
  }

  final body = bodyNode;
  if (body == null) {
    throw StateError('lambda must have a body expression');
  }

  // Parse parameters.
  final paramNames = <String>[];
  var defaultCount = 0;

  final params = paramsNode;
  if (params != null) {
    for (final child in params.children) {
      if (child is NodeChild && child.node.ruleName == 'lambda_param') {
        final info = _parseLambdaParam(compiler, child.node);
        paramNames.add(info.name);
        if (info.hasDefault) {
          defaultCount += 1;
        }
      }
    }
  }

  // Compile body as nested CodeObject.
  compiler.enterScope(paramNames);
  compiler.compileNode(NodeChild(body));
  compiler.emit(_op(Op.return_));

  final scope = compiler.exitScope();
  final bodyCode = CodeObject(
    instructions: scope.instructions,
    constants: scope.constants,
    names: scope.names,
  );

  final codeIdx = compiler.addConstant(CodeValue(bodyCode));
  compiler.emit(_op(Op.loadConst), IndexOperand(codeIdx));

  var flags = 0;
  if (defaultCount > 0) {
    flags |= 0x01;
  }
  compiler.emit(_op(Op.makeFunction), IndexOperand(flags));
}

/// Parses a lambda parameter.
_ParamInfo _parseLambdaParam(GenericCompiler compiler, ASTNode node) {
  final tokens = _childTokens(node);
  final subNodes = _childNodes(node);

  if (_hasToken(node, '*')) {
    final name = _firstName(tokens);
    return _ParamInfo(name: name, kind: 'varargs', hasDefault: false);
  } else if (_hasToken(node, '**')) {
    final name = _firstName(tokens);
    return _ParamInfo(name: name, kind: 'kwargs', hasDefault: false);
  } else if (_hasToken(node, '=')) {
    final name = _firstName(tokens);
    if (subNodes.isNotEmpty) {
      compiler.compileNode(NodeChild(subNodes.first));
    }
    return _ParamInfo(name: name, kind: 'default', hasDefault: true);
  } else {
    final name = tokens.isEmpty ? '' : tokens.first.value;
    return _ParamInfo(name: name, kind: 'positional', hasDefault: false);
  }
}

// ─── Section 12: registration ─────────────────────────────────────────

/// Creates a [GenericCompiler] with all Starlark rule handlers.
GenericCompiler createStarlarkCompiler() {
  final compiler = GenericCompiler();

  // -- Top-level structure --
  compiler.registerRule('file', _compileFile);
  compiler.registerRule('simple_stmt', _compileSimpleStmt);
  compiler.registerRule('suite', _compileSuite);

  // -- Simple statements --
  compiler.registerRule('assign_stmt', _compileAssignStmt);
  compiler.registerRule('return_stmt', _compileReturnStmt);
  compiler.registerRule('break_stmt', _compileBreakStmt);
  compiler.registerRule('continue_stmt', _compileContinueStmt);
  compiler.registerRule('pass_stmt', _compilePassStmt);
  compiler.registerRule('load_stmt', _compileLoadStmt);

  // -- Compound statements --
  compiler.registerRule('if_stmt', _compileIfStmt);
  compiler.registerRule('for_stmt', _compileForStmt);
  compiler.registerRule('def_stmt', _compileDefStmt);

  // -- Expressions --
  compiler.registerRule('expression', _compileExpression);
  compiler.registerRule('expression_list', _compileExpressionList);
  compiler.registerRule('or_expr', _compileOrExpr);
  compiler.registerRule('and_expr', _compileAndExpr);
  compiler.registerRule('not_expr', _compileNotExpr);
  compiler.registerRule('comparison', _compileComparison);

  // -- Binary operations (all use the same handler) --
  compiler.registerRule('arith', _compileBinaryOp);
  compiler.registerRule('term', _compileBinaryOp);
  compiler.registerRule('shift', _compileBinaryOp);
  compiler.registerRule('bitwise_or', _compileBinaryOp);
  compiler.registerRule('bitwise_xor', _compileBinaryOp);
  compiler.registerRule('bitwise_and', _compileBinaryOp);

  // -- Unary and power --
  compiler.registerRule('factor', _compileFactor);
  compiler.registerRule('power', _compilePower);

  // -- Primary expressions --
  compiler.registerRule('primary', _compilePrimary);

  // -- Atoms --
  compiler.registerRule('atom', _compileAtom);

  // -- Collection literals --
  compiler.registerRule('list_expr', _compileListExpr);
  compiler.registerRule('dict_expr', _compileDictExpr);
  compiler.registerRule('paren_expr', _compileParenExpr);

  // -- Lambda --
  compiler.registerRule('lambda_expr', _compileLambdaExpr);

  // -- Pass-through rules (handled by GenericCompiler automatically) --
  // statement, compound_stmt, small_stmt -- all have a single child

  return compiler;
}
