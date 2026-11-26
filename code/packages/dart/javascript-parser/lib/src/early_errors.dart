/// Early errors for redeclarations in a block: ECMA-262 §14.2.1
/// (duplicate lexical names, lexical/var clashes), plus `yield`,
/// assignment-target, and postfix/prefix operand checks.
///
/// The walk is over the CST with an explicit stack (no recursion) in
/// a single pass — linear however blocks nest, and unable to
/// overflow on deep nesting.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;

import 'function_errors.dart' show checkFunctionErrors;

/// An early error: a program of the right shape refused before any
/// code runs. The [message] text is identical to the reference's
/// `Result::Err(String)`; `toString` returns it bare so wrappers
/// compose exactly like the reference's `format!`.
class EarlyError implements Exception {
  const EarlyError(this.message);

  final String message;

  @override
  String toString() => message;
}

/// Check every block and switch case block under [root]. Returns
/// normally on success; throws a located message string on the first
/// violation. (The reference returns `Result<(), String>`; Dart
/// lanes throw — the message text is identical.)
///
/// Function-level, strict-mode and template rules run first via
/// [FunctionErrors.check].
void checkEarlyErrors(ASTNode root) {
  checkFunctionErrors(root);
  _StepEnter? _asEnter(Object step) => step is _StepEnter ? step : null;

  final active = <String, int>{};
  final saved = <Map<String, int>>[];
  final stack = <Object>[
    _StepEnter(root, hasUseStrictDirective(root), false, false, false)
  ];
  while (stack.isNotEmpty) {
    final step = stack.removeLast();
    if (step is _StepLeaveScope) {
      for (final name in step.names) {
        final count = active[name];
        if (count != null) {
          if (count <= 1) {
            active.remove(name);
          } else {
            active[name] = count - 1;
          }
        }
      }
      continue;
    }
    if (step is _StepLeaveBoundary) {
      active
        ..clear()
        ..addAll(saved.isNotEmpty ? saved.removeLast() : const {});
      continue;
    }
    final enter = _asEnter(step)!;
    final node = enter.node;
    final strict = enter.strict;
    final inStaticBlock = enter.inStaticBlock;
    final inGenerator = enter.inGenerator;
    final inParameters = enter.inParameters;
    final isStatic = node.ruleName == 'static_block';
    final inStatic = inStaticBlock || isStatic;
    switch (node.ruleName) {
      case 'block':
      case 'switch_statement':
      case 'static_block':
        final items = node.ruleName == 'switch_statement'
            ? caseBlockItems(node)
            : blockItems(node);
        final names = checkDuplicates(items, strict, inStatic);
        for (final name in names) {
          active[name] = (active[name] ?? 0) + 1;
        }
        stack.add(_StepLeaveScope(names));
      case 'function_body':
      case 'class_body':
        saved.add(Map.of(active));
        active.clear();
        stack.add(_StepLeaveBoundary());
      case 'variable_statement':
        checkVars(node, active, inStatic);
      case 'yield_expression':
        if (inParameters &&
            (inGenerator || strict || hasOperandOrDelegate(node))) {
          throw EarlyError(
              'early error: `yield` expression cannot be used in formal parameters (ECMA-262 §15.3.1)');
        }
        if (inStatic) {
          throw EarlyError(
              'early error: `yield` expression cannot be used in a class static initialization block (ECMA-262 §15.7.1)');
        }
        if (strict && !inGenerator) {
          throw EarlyError(
              'early error: `yield` cannot be used in strict mode outside of a generator (ECMA-262 §13.1.1)');
        }
        if (!inGenerator && hasOperandOrDelegate(node)) {
          throw EarlyError(
              'early error: `yield` expression with operand cannot be used outside of a generator (ECMA-262 §15.1.1)');
        }
      case 'assignment_expression':
        final parts = assignmentParts(node);
        if (parts != null && invalidTarget(parts.$1, parts.$2 == '=')) {
          throw EarlyError(
              'early error: invalid left-hand side in assignment (ECMA-262 §13.15.1)');
        }
      case 'postfix_expression':
        if (hasToken(node, '++') || hasToken(node, '--')) {
          final kids = childNodes(node);
          if (kids.isNotEmpty && invalidTarget(kids.first, false)) {
            throw EarlyError(
                'early error: invalid left-hand side expression in postfix operation (ECMA-262 §13.4)');
          }
        }
      case 'unary_expression':
        if (hasToken(node, '++') || hasToken(node, '--')) {
          final kids = childNodes(node);
          if (kids.isNotEmpty && invalidTarget(kids.first, false)) {
            throw EarlyError(
                'early error: invalid left-hand side expression in prefix operation (ECMA-262 §13.4)');
          }
        }
      default:
        break;
    }
    // For-head arms, hoisted before the switch (Dart switch cases
    // cannot repeat constants; a for node matches no other arm, so
    // order is preserved).
    final rn = node.ruleName;
    final isFor = rn == 'for_statement' ||
        rn == 'for_in_statement' ||
        rn == 'for_of_statement' ||
        rn == 'for_await_of_statement';
    if (isFor && hasToken(node, 'var')) {
      for (final decl in childNodes(node)) {
        if (decl.ruleName != 'variable_declaration_list' &&
            decl.ruleName != 'variable_declaration') {
          break;
        }
        checkVars(decl, active, inStatic);
      }
    } else if (rn == 'for_in_statement' ||
        rn == 'for_of_statement' ||
        rn == 'for_await_of_statement') {
      for (final lhs in childNodes(node)) {
        if (lhs.ruleName == 'left_hand_side_expression' &&
            invalidTarget(lhs, true)) {
          throw EarlyError(
              'early error: invalid left-hand side in for-in/of loop (ECMA-262 §14.7.5)');
        }
      }
    }
    // Children in reverse, so they are entered in source order.
    final isClass = node.ruleName == 'class_declaration' ||
        node.ruleName == 'class_expression';
    final ruleName = node.ruleName;
    final isGenFn = ruleName == 'generator_declaration' ||
        ruleName == 'generator_expression' ||
        ruleName == 'async_generator_declaration' ||
        ruleName == 'async_generator_expression';
    final isMethod = ruleName == 'method_definition' ||
        ruleName == 'async_method' ||
        ruleName == 'private_method_definition';
    final isGenMethod = isMethod && hasToken(node, '*');
    final isGenerator = isGenFn || isGenMethod;

    final kids = node.children.reversed;
    for (final child in kids) {
      if (child is! ASTNode) continue;
      final childStrict = strict ||
          isClass ||
          child.ruleName == 'class_body' ||
          (child.ruleName == 'function_body' && hasUseStrictDirective(child));
      final childIsBoundary = isBoundaryRule(child.ruleName);
      final childInStatic = childIsBoundary ? false : inStatic;
      final String childRule = child.ruleName;
      final bool childInGenerator;
      if (childRule == 'function_body') {
        childInGenerator = isGenerator;
      } else if (childRule == 'concise_body' || childRule == 'static_block') {
        childInGenerator = false;
      } else if (childRule == 'function_declaration' ||
          childRule == 'function_expression' ||
          childRule == 'async_function_declaration' ||
          childRule == 'async_function_expression') {
        childInGenerator = false;
      } else if (childRule == 'formal_parameters') {
        childInGenerator =
            ruleName == 'arrow_parameters' ? inGenerator : isGenerator;
      } else if (childRule == 'arrow_parameters') {
        childInGenerator = inGenerator;
      } else {
        childInGenerator = inGenerator;
      }
      final bool childInParams;
      if (childRule == 'formal_parameters' || childRule == 'arrow_parameters') {
        childInParams = true;
      } else if (isBoundaryRule(childRule)) {
        childInParams = false;
      } else {
        childInParams = inParameters;
      }
      stack.add(_StepEnter(
          child, childStrict, childInStatic, childInGenerator, childInParams));
    }
  }
}

/// Rule 2 for one `var` binding list: none of its names may be
/// lexically declared by an enclosing block scope since the nearest
/// function boundary.
void checkVars(ASTNode decl, Map<String, int> active, bool inStaticBlock) {
  final names = <(String, int, int)>[];
  boundNames(decl, names);
  for (final (name, line, column) in names) {
    if (inStaticBlock && name == 'await') {
      throw EarlyError(
          'early error at $line:$column: `await` cannot be used as a binding identifier in a class static initialization block (ECMA-262 §15.7.1)');
    }
    if (active.containsKey(name)) {
      throw EarlyError(
          'early error at $line:$column: `$name` is declared with both var and let/const/class/function (redeclaration, ECMA-262 §14.2.1)');
    }
  }
}

/// One lexically declared name.
class Lexical {
  const Lexical(
      {required this.name,
      required this.plainFunction,
      required this.line,
      required this.column});

  final String name;

  /// A plain `function` declaration: the only kind Annex B lets repeat.
  final bool plainFunction;
  final int line;
  final int column;
}

/// Rule 1 for one scope's items. Returns the scope's lexical names.
List<String> checkDuplicates(
    List<ASTNode> items, bool strict, bool inStaticBlock) {
  final lexical = <Lexical>[];
  for (final item in items) {
    lexicallyDeclared(item, lexical);
  }
  final seen = <String, bool>{};
  for (final l in lexical) {
    if (inStaticBlock && l.name == 'await') {
      throw EarlyError(
          'early error at ${l.line}:${l.column}: `await` cannot be used as a binding identifier in a class static initialization block (ECMA-262 §15.7.1)');
    }
    final prevPlain = seen[l.name];
    if (prevPlain != null) {
      final annexB = !strict && prevPlain && l.plainFunction;
      if (!annexB) {
        throw EarlyError(
            'early error at ${l.line}:${l.column}: `${l.name}` is declared twice in one block (redeclaration, ECMA-262 §14.2.1)');
      }
    }
    seen[l.name] = l.plainFunction;
  }
  return seen.keys.toList();
}

/// The statement-list items of a `block`: its node children.
List<ASTNode> blockItems(ASTNode block) => childNodes(block);

/// Every item of every `case`/`default` clause: one CaseBlock, one
/// scope.
List<ASTNode> caseBlockItems(ASTNode switchNode) {
  final out = <ASTNode>[];
  for (final clause in childNodes(switchNode)) {
    if (clause.ruleName == 'case_clause') {
      // The first node child of a `case` clause is its test
      // expression.
      out.addAll(childNodes(clause).skip(1));
    } else if (clause.ruleName == 'default_clause') {
      out.addAll(childNodes(clause));
    }
  }
  return out;
}

/// LexicallyDeclaredNames of one statement-list item.
void lexicallyDeclared(ASTNode item, List<Lexical> out) {
  if (item.ruleName == 'statement') {
    final inner = childNodes(item);
    if (inner.length != 1) return;
    item = inner.first;
  }
  switch (item.ruleName) {
    case 'function_declaration':
      pushDeclName(item, true, out);
    case 'generator_declaration':
    case 'async_function_declaration':
    case 'async_generator_declaration':
    case 'class_declaration':
      pushDeclName(item, false, out);
    case 'decorated_class_declaration':
      for (final n in childNodes(item)) {
        if (n.ruleName == 'class_declaration') {
          pushDeclName(n, false, out);
          break;
        }
      }
    case 'lexical_declaration':
    case 'using_declaration':
    case 'await_using_declaration':
      for (final list in childNodes(item)) {
        if (list.ruleName != 'binding_list') continue;
        final names = <(String, int, int)>[];
        boundNames(list, names);
        for (final (name, line, column) in names) {
          out.add(Lexical(
              name: name, plainFunction: false, line: line, column: column));
        }
      }
    default:
      break;
  }
}

/// The declared name of a function or class declaration: the first
/// NAME token after the `function` or `class` keyword. (`async`
/// lexes as a NAME too, so the first NAME overall would be wrong for
/// `async function f`.)
void pushDeclName(ASTNode decl, bool plainFunction, List<Lexical> out) {
  var pastKeyword = false;
  for (final c in decl.children) {
    if (!pastKeyword) {
      if (c is Token &&
          !isStringToken(c) &&
          (c.value == 'function' || c.value == 'class')) {
        pastKeyword = true;
      }
      continue;
    }
    if (c is Token && isNameToken(c)) {
      out.add(Lexical(
          name: c.value,
          plainFunction: plainFunction,
          line: c.line,
          column: c.column));
      return;
    }
  }
}

/// BoundNames of a declaration list, binding, or pattern: the
/// identifiers it binds, with their positions. Property keys and
/// default-value expressions bind nothing.
void boundNames(ASTNode node, List<(String, int, int)> out) {
  final stack = [node];
  while (stack.isNotEmpty) {
    final n = stack.removeLast();
    switch (n.ruleName) {
      case 'lexical_binding':
      case 'variable_declaration':
      case 'binding_element':
      case 'object_rest_property':
        for (final c in n.children) {
          if (c is Token && isNameToken(c)) {
            out.add((c.value, c.line, c.column));
            break;
          }
          if (c is ASTNode && c.ruleName == 'binding_pattern') {
            stack.add(c);
            break;
          }
        }
      case 'binding_property':
        if (hasToken(n, ':')) {
          for (final c in childNodes(n)) {
            if (c.ruleName == 'binding_element') {
              stack.add(c);
              break;
            }
          }
        } else {
          for (final c in n.children) {
            if (c is Token && isNameToken(c)) {
              out.add((c.value, c.line, c.column));
              break;
            }
          }
        }
      case 'binding_list':
      case 'variable_declaration_list':
      case 'variable_statement':
      case 'binding_pattern':
      case 'object_binding_pattern':
      case 'array_binding_pattern':
        const wanted = {
          'lexical_binding',
          'variable_declaration',
          'variable_declaration_list',
          'binding_pattern',
          'object_binding_pattern',
          'array_binding_pattern',
          'binding_property',
          'binding_element',
          'object_rest_property',
        };
        final kids = childNodes(n).reversed;
        for (final c in kids) {
          if (wanted.contains(c.ruleName)) stack.add(c);
        }
      default:
        break;
    }
  }
}

/// Does [body] (a program or function body) open with a `"use
/// strict"` directive? A directive is a leading expression statement
/// that is a lone string literal.
bool hasUseStrictDirective(ASTNode body) {
  for (final element in childNodes(body)) {
    final tokens = <Token>[];
    collectTokens(element, tokens, 3);
    final isDirective = (tokens.length == 1 || tokens.length == 2) &&
        isStringToken(tokens[0]) &&
        (tokens.length < 2 || tokens[1].value == ';');
    if (!isDirective) return false;
    if (tokens[0].value == 'use strict') return true;
  }
  return false;
}

/// Up to [limit] tokens of [node]'s subtree, in source order.
/// Iterative, and stops as soon as it has [limit] tokens.
void collectTokens(ASTNode node, List<Token> out, int limit) {
  final stack = [(node, 0)];
  while (stack.isNotEmpty) {
    final (n, i) = stack.removeLast();
    if (out.length >= limit) return;
    if (i >= n.children.length) continue;
    stack.add((n, i + 1));
    final child = n.children[i];
    if (child is Token) {
      out.add(child);
    } else if (child is ASTNode) {
      stack.add((child, 0));
    }
  }
}

/// [node]'s node children.
List<ASTNode> childNodes(ASTNode node) => [
      for (final c in node.children)
        if (c is ASTNode) c
    ];

/// Whether any direct token child of [node] spells [value] (and is
/// not a string literal).
bool hasToken(ASTNode node, String value) {
  for (final c in node.children) {
    if (c is Token && c.value == value && !isStringToken(c)) return true;
  }
  return false;
}

/// Whether [t] is a string literal token.
bool isStringToken(Token t) => t.type == 'STRING';

/// Whether [t] is an identifier token (not a keyword, punctuator or
/// literal). In Dart the type already is the effective name, so this
/// is exactly `type == 'NAME'`.
bool isNameToken(Token t) => t.type == 'NAME';

bool isBoundaryRule(String name) => const {
      'function_declaration',
      'generator_declaration',
      'async_function_declaration',
      'async_generator_declaration',
      'function_expression',
      'generator_expression',
      'async_function_expression',
      'async_generator_expression',
      'arrow_function',
      'async_arrow_function',
      'function_body',
      'concise_body',
      'class_declaration',
      'class_expression',
      'class_body',
      'static_block',
    }.contains(name);

bool hasOperandOrDelegate(ASTNode node) =>
    hasToken(node, '*') || childNodes(node).isNotEmpty;

/// The operator of an `assignment_expression` node of the form
/// `target <assignment_operator> value`, with its two operands.
(ASTNode, String, ASTNode)? assignmentParts(ASTNode node) {
  final nds = childNodes(node);
  if (node.ruleName != 'assignment_expression' ||
      nds.length != 3 ||
      nds[1].ruleName != 'assignment_operator') {
    return null;
  }
  for (final c in nds[1].children) {
    if (c is Token) return (nds[0], c.value, nds[2]);
  }
  return null;
}

/// Is [node], as an assignment/update/for-in/of target, a Syntax
/// Error? [patternOk] says whether an array/object literal may stand
/// here as a destructuring pattern.
bool invalidTarget(ASTNode node, bool patternOk) {
  final unwrapped = unwrapParens(node);
  switch (unwrapped.ruleName) {
    case 'yield_expression':
    case 'function_expression':
    case 'generator_expression':
    case 'async_function_expression':
    case 'async_generator_expression':
    case 'class_expression':
    case 'arrow_function':
    case 'async_arrow_function':
    case 'template_literal':
      return true;
    case 'optional_chain_expression':
      return hasToken(unwrapped, '?.');
    case 'primary_expression':
      if (unwrapped.children.length == 1 && unwrapped.children.first is Token) {
        final t = unwrapped.children.first as Token;
        return t.type == 'NUMBER' ||
            t.type == 'STRING' ||
            (!isStringToken(t) &&
                (t.value == 'this' ||
                    t.value == 'true' ||
                    t.value == 'false' ||
                    t.value == 'null'));
      }
      return false;
    case 'array_literal':
      return !patternOk || arrayPatternInvalid(unwrapped);
    case 'object_literal':
      return !patternOk || objectPatternInvalid(unwrapped);
    default:
      return false;
  }
}

/// An element or property value of an assignment pattern.
bool patternElementInvalid(ASTNode elem) {
  final parts = assignmentParts(elem);
  if (parts != null) {
    if (parts.$2 != '=') return true;
    return invalidTarget(parts.$1, true);
  }
  return invalidTarget(elem, true);
}

/// The rest element's operand: no initializer, and a pattern only
/// where the caller allows one.
bool restTargetInvalid(ASTNode operand, bool patternOk) =>
    assignmentParts(operand) != null || invalidTarget(operand, patternOk);

bool arrayPatternInvalid(ASTNode array) {
  ASTNode? list;
  for (final n in childNodes(array)) {
    if (n.ruleName == 'element_list') {
      list = n;
      break;
    }
  }
  if (list == null) return false;
  final kids = list.children;
  for (var index = 0; index < kids.length; index++) {
    final child = kids[index];
    if (child is! ASTNode) continue;
    if (child.ruleName == 'spread_element') {
      if (index + 1 < kids.length) return true;
      final ops = childNodes(child);
      if (ops.isEmpty || restTargetInvalid(ops.first, true)) return true;
    } else if (patternElementInvalid(child)) {
      return true;
    }
  }
  return false;
}

bool objectPatternInvalid(ASTNode object) {
  final last = object.children.length - 1;
  for (var index = 0; index < object.children.length; index++) {
    final child = object.children[index];
    if (child is! ASTNode) continue;
    if (child.ruleName != 'property_definition') continue;
    ASTNode? spread;
    for (final n in childNodes(child)) {
      if (n.ruleName == 'object_spread_property') {
        spread = n;
        break;
      }
    }
    if (spread != null) {
      if (index + 1 < last) return true;
      final ops = childNodes(spread);
      if (ops.isEmpty || restTargetInvalid(ops.first, false)) return true;
    } else if (childNodes(child).any((n) =>
        n.ruleName == 'method_definition' || n.ruleName == 'async_method')) {
      return true;
    } else if (hasToken(child, ':')) {
      final props = childNodes(child);
      if (props.length > 1 && patternElementInvalid(props[1])) return true;
    }
  }
  return false;
}

ASTNode unwrapParens(ASTNode node) {
  const passthrough = {
    'expression',
    'assignment_expression',
    'conditional_expression',
    'nullish_coalescing_expression',
    'logical_or_expression',
    'logical_and_expression',
    'bitwise_or_expression',
    'bitwise_xor_expression',
    'bitwise_and_expression',
    'equality_expression',
    'relational_expression',
    'shift_expression',
    'additive_expression',
    'multiplicative_expression',
    'exponentiation_expression',
    'unary_expression',
    'postfix_expression',
    'left_hand_side_expression',
    'call_expression',
    'optional_chain_expression',
    'new_expression',
    'member_expression',
  };
  var current = node;
  while (true) {
    if (passthrough.contains(current.ruleName)) {
      final n = childNodes(current);
      if (n.length == 1 && current.children.length == 1) {
        current = n.first;
        continue;
      }
      return current;
    }
    if (current.ruleName == 'primary_expression') {
      final n = childNodes(current);
      if (n.length == 1 &&
          ((hasToken(current, '(') && hasToken(current, ')')) ||
              current.children.length == 1)) {
        current = n.first;
        continue;
      }
      return current;
    }
    return current;
  }
}

/// Walk steps for [checkEarlyErrors].
class _StepEnter {
  const _StepEnter(this.node, this.strict, this.inStaticBlock, this.inGenerator,
      this.inParameters);

  final ASTNode node;
  final bool strict;
  final bool inStaticBlock;
  final bool inGenerator;
  final bool inParameters;
}

class _StepLeaveScope {
  const _StepLeaveScope(this.names);

  final List<String> names;
}

class _StepLeaveBoundary {
  const _StepLeaveBoundary();
}
