/// Function-level, strict-mode and template early errors: the
/// part of ECMA-262's refusal list that belongs to functions and
/// strict mode (`early_errors.dart` holds blocks, `yield` and
/// assignment targets).
///
/// One pass over the CST with an explicit stack (no recursion).
/// Each stack entry carries a small [_Ctx]: strictness, `await`
/// reservation, and `super` permission.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart'
    hide Program, collectTokens;

import 'early_errors.dart'
    show
        EarlyError,
        boundNames,
        childNodes,
        collectTokens,
        hasToken,
        hasUseStrictDirective,
        isNameToken,
        isStringToken,
        lexicallyDeclared,
        Lexical;

/// What the code being walked is allowed to contain.
class _Ctx {
  const _Ctx(
      {required this.strict,
      required this.inAsync,
      required this.inAsyncParams,
      required this.superProp});

  /// Strict mode code: `"use strict"`, a class, or the body and
  /// parameters of a function whose body says so.
  final bool strict;

  /// Inside an async function: `await` is a keyword, never an
  /// identifier.
  final bool inAsync;

  /// Inside the parameter list of an async function: even an
  /// `await` *expression* is an error there.
  final bool inAsyncParams;

  /// `super.x` is allowed: methods, class fields and static blocks,
  /// and the arrow functions inside them.
  final bool superProp;
}

/// Words that are identifiers in sloppy code and reserved in strict
/// code. `yield` has its own rule; `let` is checked in
/// [_checkReference].
const List<String> _strictReserved = [
  'implements',
  'interface',
  'package',
  'private',
  'protected',
  'public',
  'static',
];

/// How a function-like node is shaped, from its rule name.
class _FunctionKind {
  const _FunctionKind(
      {required this.isAsync,
      required this.isArrow,
      required this.isMethod,
      required this.isExpression});

  final bool isAsync;
  final bool isArrow;
  final bool isMethod;

  /// A function *expression*: its own name is a binding inside the
  /// body.
  final bool isExpression;
}

_FunctionKind? _functionKind(ASTNode node) {
  switch (node.ruleName) {
    case 'function_declaration':
    case 'generator_declaration':
      return const _FunctionKind(
          isAsync: false, isArrow: false, isMethod: false, isExpression: false);
    case 'function_expression':
    case 'generator_expression':
      return const _FunctionKind(
          isAsync: false, isArrow: false, isMethod: false, isExpression: true);
    case 'async_function_declaration':
    case 'async_generator_declaration':
      return const _FunctionKind(
          isAsync: true, isArrow: false, isMethod: false, isExpression: false);
    case 'async_function_expression':
    case 'async_generator_expression':
      return const _FunctionKind(
          isAsync: true, isArrow: false, isMethod: false, isExpression: true);
    case 'arrow_function':
      return const _FunctionKind(
          isAsync: false, isArrow: true, isMethod: false, isExpression: false);
    case 'async_arrow_function':
      return const _FunctionKind(
          isAsync: true, isArrow: true, isMethod: false, isExpression: false);
    case 'method_definition':
      return const _FunctionKind(
          isAsync: false, isArrow: false, isMethod: true, isExpression: false);
    case 'async_method':
      return const _FunctionKind(
          isAsync: true, isArrow: false, isMethod: true, isExpression: false);
    case 'private_method_definition':
      return _FunctionKind(
          isAsync: hasToken(node, 'async'),
          isArrow: false,
          isMethod: true,
          isExpression: false);
    default:
      return null;
  }
}

/// Check every function, strict-mode rule and template under [root].
void checkFunctionErrors(ASTNode root) {
  var ctx = _Ctx(
      strict: hasUseStrictDirective(root),
      inAsync: false,
      inAsyncParams: false,
      // The program itself is not inside a function, so `super` here
      // is left alone (top-level `super.x` is a known gap).
      superProp: true);
  final stack = [(root, ctx)];
  while (stack.isNotEmpty) {
    final (node, c) = stack.removeLast();
    ctx = c;
    _checkNode(node, ctx);
    for (final child in node.children.reversed) {
      if (child is ASTNode) {
        stack.add((child, _childContext(node, child, ctx)));
      }
    }
  }
}

/// The context [child] of [node] is walked in. (The reference
/// returns a closure so the per-function work is done once; Dart
/// inlines the equivalent decisions per child.)
_Ctx _childContext(ASTNode node, ASTNode child, _Ctx ctx) {
  final kind = _functionKind(node);
  if (kind != null) {
    final body = _functionBodyOf(node);
    final strict = ctx.strict || (body != null && hasUseStrictDirective(body));
    final base = _Ctx(
        strict: strict,
        inAsync: kind.isAsync,
        inAsyncParams: false,
        superProp: kind.isMethod
            ? true
            : kind.isArrow
                ? ctx.superProp
                : false);
    switch (child.ruleName) {
      case 'formal_parameters':
      case 'formal_parameter':
      case 'arrow_parameters':
        return _Ctx(
            strict: base.strict,
            inAsync: kind.isArrow && !kind.isAsync ? ctx.inAsync : base.inAsync,
            inAsyncParams: kind.isAsync,
            superProp: base.superProp);
      case 'concise_body':
      case 'function_body':
        if (kind.isArrow && !kind.isAsync) {
          return _Ctx(
              strict: base.strict,
              inAsync: false,
              inAsyncParams: base.inAsyncParams,
              superProp: base.superProp);
        }
        return base;
      default:
        return base;
    }
  }
  switch (node.ruleName) {
    case 'call_expression':
      // `await(x)` is an await expression, which the grammar cannot
      // parse yet: it reads a call of an identifier named `await`.
      // Leave that callee alone.
      return _Ctx(
          strict: ctx.strict,
          inAsync: ctx.inAsync && !_isBareAwait(child),
          inAsyncParams: ctx.inAsyncParams,
          superProp: ctx.superProp);
    case 'class_declaration':
    case 'class_expression':
      final isBody = child.ruleName == 'class_body';
      return _Ctx(
          strict: true,
          inAsync: isBody ? false : ctx.inAsync,
          inAsyncParams: false,
          superProp: isBody ? false : ctx.superProp);
    case 'class_field_declaration':
    case 'static_block':
      return const _Ctx(
          strict: true, inAsync: false, inAsyncParams: false, superProp: true);
    default:
      return ctx;
  }
}

/// Is [node] just the identifier `await` (through single-child
/// wrappers)?
bool _isBareAwait(ASTNode node) {
  var current = node;
  while (true) {
    final kids = current.children;
    if (kids.length == 1 && kids.first is ASTNode) {
      current = kids.first as ASTNode;
    } else if (kids.length == 1 && kids.first is Token) {
      final t = kids.first as Token;
      return t.value == 'await' && isNameToken(t);
    } else {
      return false;
    }
  }
}

/// The `function_body` of a function-like node (an arrow's sits
/// inside its `concise_body`).
ASTNode? _functionBodyOf(ASTNode node) {
  for (final child in childNodes(node)) {
    if (child.ruleName == 'function_body') return child;
    if (child.ruleName == 'concise_body') {
      for (final n in childNodes(child)) {
        if (n.ruleName == 'function_body') return n;
      }
    }
  }
  return null;
}

Token? _firstName(ASTNode node) {
  for (final c in node.children) {
    if (c is Token && isNameToken(c)) return c;
  }
  return null;
}

String _at(Token token) => 'early error at ${token.line}:${token.column}';

/// The per-node rules.
void _checkNode(ASTNode node, _Ctx ctx) {
  for (final child in node.children) {
    if (child is Token) _checkLiteral(child, ctx);
  }
  final kind = _functionKind(node);
  if (kind != null) _checkFunction(node, kind, ctx);
  switch (node.ruleName) {
    case 'with_statement':
      if (ctx.strict) {
        throw EarlyError(
            'early error: `with` statement is not allowed in strict mode code (ECMA-262 §14.11.1)');
      }
    case 'primary_expression':
      final kids = childNodes(node);
      Token? first;
      for (final c in node.children) {
        if (c is Token && isNameToken(c)) {
          first = c;
          break;
        }
      }
      if (first != null && node.children.length == 1) {
        _checkReference(first, ctx);
      }
      // An untagged template: every escape must be valid. A tagged
      // template never sits directly in a `primary_expression`.
      for (final template in kids) {
        if (template.ruleName != 'template_literal') continue;
        for (final piece in template.children) {
          if (piece is Token) {
            final why = templateEscapeError(piece.value);
            if (why != null) {
              throw EarlyError(
                  '${_at(piece)}: $why in a template literal (ECMA-262 §13.2.8.1)');
            }
          }
        }
      }
    case 'labelled_statement':
      final t = _firstName(node);
      if (t != null) _checkReference(t, ctx);
    case 'variable_declaration':
    case 'lexical_binding':
    case 'binding_element':
    case 'formal_parameter':
    case 'object_rest_property':
    case 'catch_clause':
      final t = _firstName(node);
      if (t != null) _checkBinding(t, ctx);
    case 'binding_property':
      if (!hasToken(node, ':')) {
        final t = _firstName(node);
        if (t != null) _checkBinding(t, ctx);
      }
    case 'await_expression':
      if (ctx.inAsyncParams) {
        throw EarlyError(
            'early error: `await` expression cannot be used in async function parameters (ECMA-262 §15.8.1)');
      }
    case 'optional_chain_expression':
      var afterChain = false;
      for (final child in node.children) {
        if (child is Token && child.value == '?.' && !isStringToken(child)) {
          afterChain = true;
        } else if (child is ASTNode &&
            afterChain &&
            child.ruleName == 'template_literal') {
          throw EarlyError(
              'early error: a template literal cannot follow an optional chain (ECMA-262 §13.3.1)');
        }
      }
    case 'property_definition':
      for (final n in childNodes(node)) {
        if (n.ruleName == 'async_method') {
          _checkAsyncLine(n);
          break;
        }
      }
    case 'member_expression':
      final first = node.children.isNotEmpty ? node.children.first : null;
      final isSuper =
          first is Token && first.value == 'super' && !isStringToken(first);
      if (isSuper && !ctx.superProp) {
        throw EarlyError(
            'early error: `super` property access is only allowed in methods (ECMA-262 §13.3.7.1)');
      }
    case 'array_binding_pattern':
      final list = <Object>[];
      for (final c in node.children) {
        if (c is Token && (c.value == '[' || c.value == ']')) continue;
        list.add(c);
      }
      for (var index = 0; index < list.length; index++) {
        final item = list[index];
        if (item is ASTNode &&
            item.ruleName == 'binding_element' &&
            hasToken(item, '...') &&
            index + 1 < list.length) {
          throw EarlyError(
              'early error: a rest element must be last in an array binding pattern (ECMA-262 §14.3.3)');
        }
      }
    case 'for_of_statement':
    case 'for_await_of_statement':
      for (final n in childNodes(node)) {
        if ((n.ruleName == 'binding_element' ||
                n.ruleName == 'variable_declaration') &&
            hasToken(n, '=')) {
          throw EarlyError(
              'early error: a for-of loop variable cannot have an initializer (ECMA-262 §14.7.5.1)');
        }
      }
    case 'for_in_statement':
      for (final n in childNodes(node)) {
        if (n.ruleName == 'binding_element' && hasToken(n, '=')) {
          throw EarlyError(
              'early error: a for-in loop variable cannot have an initializer (ECMA-262 §14.7.5.1)');
        }
      }
    default:
      break;
  }
}

/// Strict-mode rules for a literal token: legacy octal escapes in
/// strings and legacy octal numbers.
void _checkLiteral(Token token, _Ctx ctx) {
  if (!ctx.strict) return;
  if (token.type == 'STRING' && hasLegacyOctalEscape(token.value)) {
    throw EarlyError(
        '${_at(token)}: octal escape sequences are not allowed in strict mode code (ECMA-262 §12.9.4.1)');
  }
  if (token.type == 'NUMBER' &&
      token.value.startsWith('0') &&
      token.value.length > 1 &&
      _isAsciiDigit(token.value.codeUnitAt(1))) {
    throw EarlyError(
        '${_at(token)}: legacy octal numeric literals are not allowed in strict mode code (ECMA-262 §12.9.3.1)');
  }
}

bool _isAsciiDigit(int unit) => unit >= 0x30 && unit <= 0x39;

bool _isAsciiHexDigit(int unit) =>
    _isAsciiDigit(unit) ||
    (unit >= 0x41 && unit <= 0x46) ||
    (unit >= 0x61 && unit <= 0x66);

/// Does a string literal's source spelling contain `\1`..`\9`, or
/// `\0` followed by a digit? (`\0` alone is the NUL escape and stays
/// legal.)
bool hasLegacyOctalEscape(String spelling) {
  final units = spelling.codeUnits;
  var i = 0;
  while (i < units.length) {
    if (units[i] != 0x5C) {
      i += 1;
      continue;
    }
    final next = i + 1 < units.length ? units[i + 1] : -1;
    if (next == 0x30) {
      final after = i + 2 < units.length ? units[i + 2] : -1;
      if (after < 0 || !_isAsciiDigit(after)) {
        i += 2;
        continue;
      }
      return true;
    }
    if (next >= 0 && _isAsciiDigit(next)) return true;
    i += 2;
  }
  return false;
}

/// The first invalid escape sequence in a template piece, if any. A
/// piece is the raw source of one `TEMPLATE_*` token, delimiters
/// included.
String? templateEscapeError(String raw) {
  final units = raw.codeUnits;
  bool hex(int i) => i < units.length && _isAsciiHexDigit(units[i]);
  var i = 0;
  while (i < units.length) {
    if (units[i] != 0x5C) {
      i += 1;
      continue;
    }
    if (i + 1 >= units.length) {
      i += 2;
      continue;
    }
    final c = units[i + 1];
    if (c == 0x30) {
      if (i + 2 < units.length && _isAsciiDigit(units[i + 2])) {
        return 'octal escape sequence';
      }
      i += 2;
    } else if (c >= 0x31 && c <= 0x39) {
      return 'octal escape sequence';
    } else if (c == 0x78) {
      if (!(hex(i + 2) && hex(i + 3))) {
        return 'invalid hexadecimal escape sequence';
      }
      i += 4;
    } else if (c == 0x75) {
      if (i + 2 < units.length && units[i + 2] == 0x7B) {
        var j = i + 3;
        var value = 0;
        var digits = 0;
        while (hex(j)) {
          value = value * 16 + _hexVal(units[j]);
          digits += 1;
          j += 1;
          if (value > 0x10FFFF) break;
        }
        if (digits == 0 ||
            j >= units.length ||
            units[j] != 0x7D ||
            value > 0x10FFFF) {
          return 'invalid Unicode escape sequence';
        }
        i = j + 1;
      } else {
        if (!(hex(i + 2) && hex(i + 3) && hex(i + 4) && hex(i + 5))) {
          return 'invalid Unicode escape sequence';
        }
        i += 6;
      }
    } else {
      i += 2;
    }
  }
  return null;
}

int _hexVal(int unit) {
  if (unit <= 0x39) return unit - 0x30;
  if (unit <= 0x46) return unit - 0x41 + 10;
  return unit - 0x61 + 10;
}

/// An identifier *reference* or label in the current context.
void _checkReference(Token token, _Ctx ctx) {
  if (ctx.inAsync && token.value == 'await') {
    throw EarlyError(
        '${_at(token)}: `await` cannot be used as an identifier in an async function (ECMA-262 §13.1.1)');
  }
  if (ctx.strict &&
      (_strictReserved.contains(token.value) || token.value == 'let')) {
    throw EarlyError(
        '${_at(token)}: `${token.value}` is a reserved word in strict mode code (ECMA-262 §13.1.1)');
  }
}

/// A name being *bound* (a parameter, `var`, `let`, `catch`
/// parameter...).
void _checkBinding(Token token, _Ctx ctx) {
  _checkReference(token, ctx);
  if (ctx.strict && (token.value == 'eval' || token.value == 'arguments')) {
    throw EarlyError(
        '${_at(token)}: `${token.value}` cannot be a binding name in strict mode code (ECMA-262 §13.1.1)');
  }
}

/// No line terminator between `async` and what follows it.
void _checkAsyncLine(ASTNode node) {
  if (node.children.isEmpty) return;
  final first = node.children.first;
  if (first is! Token || first.value != 'async' || isStringToken(first)) {
    return;
  }
  int? nextLine;
  if (node.children.length > 1) {
    final second = node.children[1];
    if (second is Token) {
      nextLine = second.line;
    } else if (second is ASTNode) {
      final tokens = <Token>[];
      collectTokens(second, tokens, 1);
      if (tokens.isNotEmpty) nextLine = tokens.first.line;
    }
  }
  if (nextLine != null && nextLine != first.line) {
    throw EarlyError(
        '${_at(first)}: no line terminator is allowed after `async` (ECMA-262 §15.8)');
  }
}

/// The parameters of a function-like node: the `formal_parameter`
/// nodes and the container that holds them (for the rest-element
/// rule).
(List<ASTNode>, ASTNode?) _parameters(ASTNode node) {
  ASTNode holder = node;
  for (final n in childNodes(node)) {
    if (n.ruleName == 'arrow_parameters') {
      holder = n;
      break;
    }
  }
  for (final n in childNodes(holder)) {
    if (n.ruleName == 'formal_parameters') {
      return (
        [
          for (final p in childNodes(n))
            if (p.ruleName == 'formal_parameter') p
        ],
        n
      );
    }
  }
  return (
    [
      for (final p in childNodes(holder))
        if (p.ruleName == 'formal_parameter') p
    ],
    null
  );
}

/// The names bound by one `formal_parameter`.
void _parameterNames(ASTNode param, List<(String, int, int)> out) {
  for (final child in param.children) {
    if (child is Token && isNameToken(child)) {
      out.add((child.value, child.line, child.column));
      return;
    }
    if (child is ASTNode && child.ruleName == 'binding_pattern') {
      boundNames(child, out);
      return;
    }
  }
}

/// A `formal_parameter` is simple when it is a bare identifier: no
/// default, no rest, no pattern.
bool _isSimpleParameter(ASTNode param) =>
    param.children.length == 1 &&
    param.children.first is Token &&
    isNameToken(param.children.first as Token);

/// Parameters, directive and body of one function.
void _checkFunction(ASTNode node, _FunctionKind kind, _Ctx ctx) {
  final (params, container) = _parameters(node);
  final body = _functionBodyOf(node);
  final hasDirective = body != null && hasUseStrictDirective(body);
  final strict = ctx.strict || hasDirective;

  if (container != null) {
    var seenRest = false;
    for (final child in container.children) {
      if (seenRest) {
        throw EarlyError(
            'early error: a rest parameter must be the last formal parameter (ECMA-262 §15.1.1)');
      }
      if (child is ASTNode &&
          child.ruleName == 'formal_parameter' &&
          hasToken(child, '...')) {
        seenRest = true;
      }
    }
  }

  Token? bareArrowParam;
  if (kind.isArrow) {
    for (final n in childNodes(node)) {
      if (n.ruleName == 'arrow_parameters') {
        for (final c in n.children) {
          if (c is Token && isNameToken(c)) {
            bareArrowParam = c;
            break;
          }
        }
        break;
      }
    }
    if (params.isNotEmpty) bareArrowParam = null;
  }

  final simple = params.every(_isSimpleParameter);
  if (hasDirective && !simple) {
    throw EarlyError(
        'early error: a function with non-simple parameters cannot have a "use strict" directive (ECMA-262 §15.2.1)');
  }

  final names = <(String, int, int)>[];
  for (final param in params) {
    _parameterNames(param, names);
  }
  if (bareArrowParam != null) {
    names.add(
        (bareArrowParam.value, bareArrowParam.line, bareArrowParam.column));
  }

  final uniqueRequired = strict || !simple || kind.isArrow || kind.isMethod;
  if (uniqueRequired) {
    final seen = <String>{};
    for (final (name, line, column) in names) {
      if (!seen.add(name)) {
        throw EarlyError(
            'early error at $line:$column: duplicate parameter name `$name` (ECMA-262 §15.2.1)');
      }
    }
  }
  if (kind.isAsync) {
    for (final (name, line, column) in names) {
      if (name == 'await') {
        throw EarlyError(
            'early error at $line:$column: `await` cannot be a parameter name of an async function (ECMA-262 §15.8.1)');
      }
    }
  }

  if (!kind.isMethod && !kind.isArrow) {
    final name = _functionName(node);
    if (name != null) {
      if (strict && (name.value == 'eval' || name.value == 'arguments')) {
        throw EarlyError(
            '${_at(name)}: `${name.value}` cannot be a function name in strict mode code (ECMA-262 §15.2.1)');
      }
      if (strict && _strictReserved.contains(name.value)) {
        throw EarlyError(
            '${_at(name)}: `${name.value}` is a reserved word in strict mode code (ECMA-262 §13.1.1)');
      }
      if (name.value == 'await' && kind.isAsync && kind.isExpression) {
        throw EarlyError(
            '${_at(name)}: `await` cannot name an async function expression (ECMA-262 §15.8.1)');
      }
      if (name.value == 'await' && ctx.inAsync && !kind.isExpression) {
        throw EarlyError(
            '${_at(name)}: `await` cannot be a function name in an async function (ECMA-262 §13.1.1)');
      }
    }
  }

  if (body != null) {
    final paramNames = <String>{for (final (n, _, _) in names) n};
    if (paramNames.isNotEmpty) {
      final lexical = <Lexical>[];
      for (var element in childNodes(body)) {
        while (element.ruleName == 'source_element' ||
            element.ruleName == 'statement') {
          final inner = childNodes(element);
          if (inner.length != 1) break;
          element = inner.first;
        }
        if (element.ruleName == 'lexical_declaration' ||
            element.ruleName == 'using_declaration' ||
            element.ruleName == 'await_using_declaration' ||
            element.ruleName == 'class_declaration' ||
            element.ruleName == 'decorated_class_declaration') {
          lexicallyDeclared(element, lexical);
        }
      }
      for (final l in lexical) {
        if (paramNames.contains(l.name)) {
          throw EarlyError(
              'early error at ${l.line}:${l.column}: `${l.name}` is both a parameter and a lexical declaration of the body (ECMA-262 §15.2.1)');
        }
      }
    }
  }
}

/// The binding name of a function declaration or expression.
Token? _functionName(ASTNode node) {
  var pastKeyword = false;
  for (final c in node.children) {
    if (!pastKeyword) {
      if (c is Token && !isStringToken(c) && c.value == 'function') {
        pastKeyword = true;
      }
      continue;
    }
    if (c is Token && isNameToken(c)) return c;
  }
  return null;
}
