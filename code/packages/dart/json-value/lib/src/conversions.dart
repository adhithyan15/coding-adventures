import 'dart:collection';

import 'package:coding_adventures_json_parser/json_parser.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';

import 'constants.dart';
import 'errors.dart';
import 'value.dart';

/// Validates UTF-16 scalar pairs and returns UTF-8 byte length incrementally.
int _validateScalarsAndCountUtf8Bytes(
  String text, {
  required JsonValueException invalidError,
  int? maxBytes,
}) {
  var bytes = 0;
  for (var i = 0; i < text.length; i++) {
    final cu = text.codeUnitAt(i);
    if (cu <= utf8OneByteMax) {
      bytes += 1;
    } else if (cu <= utf8TwoByteMax) {
      bytes += utf8TwoByteWidth;
    } else if (cu >= highSurrogateMin && cu <= highSurrogateMax) {
      if (i + 1 >= text.length) {
        throw invalidError;
      }
      final next = text.codeUnitAt(i + 1);
      if (next < lowSurrogateMin || next > lowSurrogateMax) {
        throw invalidError;
      }
      i++;
      bytes += utf8FourByteWidth;
    } else if (cu >= lowSurrogateMin && cu <= lowSurrogateMax) {
      throw invalidError;
    } else {
      bytes += utf8ThreeByteWidth;
    }
    if (maxBytes != null && bytes > maxBytes) {
      throw const JsonValueException.budgetExceeded();
    }
  }
  return bytes;
}

/// String-aware bracket nesting scan rejecting excessive or unbalanced depth.
void _rejectExcessiveNesting(String text) {
  var depth = 0;
  var inString = false;
  for (var i = 0; i < text.length; i++) {
    final cu = text.codeUnitAt(i);
    if (inString) {
      if (cu == charBackslash) {
        i++; // escaped char cannot terminate the string
      } else if (cu == charDoubleQuote) {
        inString = false;
      }
    } else if (cu == charDoubleQuote) {
      inString = true;
    } else if (cu == charLeftBracket || cu == charLeftBrace) {
      depth++;
      if (depth > maxNestingDepth) {
        throw const JsonValueException.nestingTooDeep();
      }
    } else if (cu == charRightBracket || cu == charRightBrace) {
      depth--;
      if (depth < 0) {
        throw const JsonValueException.invalidSyntax();
      }
    }
  }
}

int _parseHex4(String raw, int start) {
  if (start + hexEscapeDigits > raw.length) {
    throw const JsonValueException.invalidString();
  }
  final slice = raw.substring(start, start + hexEscapeDigits);
  final value = int.tryParse(slice, radix: hexRadix);
  if (value == null || value < 0) {
    throw const JsonValueException.invalidString();
  }
  return value;
}

/// Decodes the unquoted inner content of an RFC 8259 JSON `STRING` token.
///
/// Rejects raw control characters (`< 0x20`), unknown escapes, and unpaired
/// UTF-16 surrogates (combining valid high+low pairs into astral scalars).
String _decodeJsonStringToken(String inner) {
  final out = StringBuffer();
  for (var i = 0; i < inner.length; i++) {
    final cu = inner.codeUnitAt(i);
    if (cu < minUnescapedStringCodeUnit || cu == charDoubleQuote) {
      throw const JsonValueException.invalidString();
    }
    if (cu != charBackslash) {
      if (cu >= highSurrogateMin && cu <= highSurrogateMax) {
        if (i + 1 >= inner.length) {
          throw const JsonValueException.invalidString();
        }
        final next = inner.codeUnitAt(i + 1);
        if (next < lowSurrogateMin || next > lowSurrogateMax) {
          throw const JsonValueException.invalidString();
        }
        i++;
        out.writeCharCode(cu);
        out.writeCharCode(next);
      } else if (cu >= lowSurrogateMin && cu <= lowSurrogateMax) {
        throw const JsonValueException.invalidString();
      } else {
        out.writeCharCode(cu);
      }
      continue;
    }
    i++;
    if (i >= inner.length) {
      throw const JsonValueException.invalidString();
    }
    final esc = inner.codeUnitAt(i);
    switch (esc) {
      case charDoubleQuote:
        out.writeCharCode(charDoubleQuote);
      case charBackslash:
        out.writeCharCode(charBackslash);
      case charSlash:
        out.writeCharCode(charSlash);
      case charLowerB:
        out.writeCharCode(charBackspace);
      case charLowerF:
        out.writeCharCode(charFormFeed);
      case charLowerN:
        out.writeCharCode(charLineFeed);
      case charLowerR:
        out.writeCharCode(charCarriageReturn);
      case charLowerT:
        out.writeCharCode(charTab);
      case charLowerU:
        final first = _parseHex4(inner, i + 1);
        i += hexEscapeDigits;
        if (first >= highSurrogateMin && first <= highSurrogateMax) {
          if (i + 2 >= inner.length ||
              inner.codeUnitAt(i + 1) != charBackslash ||
              inner.codeUnitAt(i + 2) != charLowerU) {
            throw const JsonValueException.invalidString();
          }
          final second = _parseHex4(inner, i + 3);
          if (second < lowSurrogateMin || second > lowSurrogateMax) {
            throw const JsonValueException.invalidString();
          }
          i += 2 + hexEscapeDigits;
          final codePoint = astralPlaneBase +
              (((first & surrogatePayloadMask) << surrogateShiftBits) |
                  (second & surrogatePayloadMask));
          out.writeCharCode(codePoint);
        } else if (first >= lowSurrogateMin && first <= lowSurrogateMax) {
          throw const JsonValueException.invalidString();
        } else {
          out.writeCharCode(first);
        }
      default:
        throw const JsonValueException.invalidString();
    }
  }
  return out.toString();
}

JsonNumber _parseJsonNumberToken(String raw) {
  if (raw.length > maxNumberLength) {
    throw const JsonValueException.invalidNumber();
  }
  if (!rfc8259NumberPattern.hasMatch(raw)) {
    throw const JsonValueException.invalidNumber();
  }
  if (decimalOrExponentPattern.hasMatch(raw)) {
    final parsed = double.tryParse(raw);
    if (parsed == null || !parsed.isFinite) {
      throw const JsonValueException.invalidNumber();
    }
    return JsonNumber.decimal(parsed);
  }
  final asInt = int.tryParse(raw);
  if (asInt != null) {
    return JsonNumber.integer(asInt);
  }
  final asBigInt = BigInt.tryParse(raw);
  if (asBigInt == null) {
    throw const JsonValueException.invalidNumber();
  }
  return JsonNumber.bigInteger(asBigInt);
}

bool _isValueToken(Token token) => switch (token.type) {
      tokenString ||
      tokenNumber ||
      tokenTrue ||
      tokenFalse ||
      tokenNull =>
        true,
      _ => false,
    };

/// Converts a value-bearing lexer [Token] into a [JsonValue].
JsonValue jsonValueFromToken(Token token) => switch (token.type) {
      tokenString => JsonString(_decodeJsonStringToken(token.value)),
      tokenNumber => _parseJsonNumberToken(token.value),
      tokenTrue => JsonBool.trueValue,
      tokenFalse => JsonBool.falseValue,
      tokenNull => JsonNull.instance,
      _ => throw const JsonValueException.invalidAst(),
    };

final class _VisitBudget {
  int count = 0;

  void visit() {
    count++;
    if (count > maxVisitedNodes) {
      throw const JsonValueException.budgetExceeded();
    }
  }
}

JsonValue _fromAstNode(ASTNode node, int depth, _VisitBudget budget) {
  if (depth > maxNestingDepth) {
    throw const JsonValueException.nestingTooDeep();
  }
  budget.visit();
  switch (node.ruleName) {
    case ruleValue:
      for (final child in node.children) {
        if (child is ASTNode) {
          return _fromAstNode(child, depth, budget);
        }
        if (child is Token && _isValueToken(child)) {
          return jsonValueFromToken(child);
        }
      }
      throw const JsonValueException.invalidAst();
    case ruleObject:
      final pairs = LinkedHashMap<String, JsonValue>();
      for (final child in node.children) {
        if (child is ASTNode && child.ruleName == rulePair) {
          budget.visit();
          String? key;
          JsonValue? value;
          for (final part in child.children) {
            if (key == null && part is Token && part.type == tokenString) {
              key = _decodeJsonStringToken(part.value);
            } else if (value == null && part is ASTNode) {
              value = _fromAstNode(part, depth + 1, budget);
            } else if (key != null &&
                value == null &&
                part is Token &&
                _isValueToken(part)) {
              value = jsonValueFromToken(part);
            }
          }
          if (key == null || value == null) {
            throw const JsonValueException.invalidAst();
          }
          // LinkedHashMap preserves original insertion slot on overwrite.
          pairs[key] = value;
        }
      }
      return JsonObject(pairs);
    case ruleArray:
      final elements = <JsonValue>[];
      for (final child in node.children) {
        if (child is ASTNode && child.ruleName == ruleValue) {
          elements.add(_fromAstNode(child, depth + 1, budget));
        } else if (child is Token && _isValueToken(child)) {
          budget.visit();
          elements.add(jsonValueFromToken(child));
        }
      }
      return JsonArray(elements);
    default:
      throw const JsonValueException.invalidAst();
  }
}

/// Converts a `coding_adventures_json_parser` [ASTNode] tree into a [JsonValue].
JsonValue jsonValueFromAst(ASTNode node) =>
    _fromAstNode(node, 0, _VisitBudget());

/// Parses strict RFC 8259 JSON [text] into an immutable [JsonValue].
JsonValue parseJsonValue(String text) {
  _validateScalarsAndCountUtf8Bytes(
    text,
    invalidError: const JsonValueException.invalidString(),
    maxBytes: maxSourceBytes,
  );
  _rejectExcessiveNesting(text);
  try {
    final ast = parseJson(text);
    return jsonValueFromAst(ast);
  } on JsonValueException {
    rethrow;
  } on LexerError {
    throw const JsonValueException.invalidSyntax();
  } on GrammarDepthExceededError {
    throw const JsonValueException.nestingTooDeep();
  } on GrammarParseError {
    throw const JsonValueException.invalidSyntax();
  } on StackOverflowError {
    throw const JsonValueException.nestingTooDeep();
  }
}

/// Parses strict RFC 8259 JSON [text] directly into fresh mutable Dart values.
Object? parseJsonNative(String text) => jsonValueToNative(parseJsonValue(text));

JsonValue _fromNativeValue(
  Object? value,
  int depth,
  Set<Object> active,
  _VisitBudget budget,
) {
  if (depth > maxNestingDepth) {
    throw const JsonValueException.nestingTooDeep();
  }
  budget.visit();
  if (value == null) return JsonNull.instance;
  if (value is bool) return JsonBool.of(value);
  if (value is int) return JsonNumber.integer(value);
  if (value is BigInt) return JsonNumber.bigInteger(value);
  if (value is double) return JsonNumber.decimal(value);
  if (value is String) {
    _validateScalarsAndCountUtf8Bytes(
      value,
      invalidError: const JsonValueException.invalidString(),
    );
    return JsonString(value);
  }
  if (value is List) {
    if (!active.add(value)) {
      throw const JsonValueException.cyclicStructure();
    }
    try {
      final elements = <JsonValue>[
        for (final item in value)
          _fromNativeValue(item, depth + 1, active, budget),
      ];
      return JsonArray(elements);
    } finally {
      active.remove(value);
    }
  }
  if (value is Map) {
    if (!active.add(value)) {
      throw const JsonValueException.cyclicStructure();
    }
    try {
      final pairs = LinkedHashMap<String, JsonValue>();
      for (final entry in value.entries) {
        final key = entry.key;
        if (key is! String) {
          throw const JsonValueException.nonStringObjectKey();
        }
        _validateScalarsAndCountUtf8Bytes(
          key,
          invalidError: const JsonValueException.invalidString(),
        );
        pairs[key] = _fromNativeValue(entry.value, depth + 1, active, budget);
      }
      return JsonObject(pairs);
    } finally {
      active.remove(value);
    }
  }
  throw const JsonValueException.unsupportedNativeType();
}

/// Converts a native Dart value tree into an immutable [JsonValue].
///
/// Enforces cycle detection (`Set.identity()`), `maxNestingDepth = 128`,
/// `maxVisitedNodes = 100000`, `String`-only map keys, finite doubles, and
/// valid UTF-16 scalar pairs.
JsonValue jsonValueFromNative(Object? value) =>
    _fromNativeValue(value, 0, Set<Object>.identity(), _VisitBudget());

Object? _toNativeValue(JsonValue value, int depth, _VisitBudget budget) {
  if (depth > maxNestingDepth) {
    throw const JsonValueException.nestingTooDeep();
  }
  budget.visit();
  return switch (value) {
    JsonNull() => null,
    JsonBool(:final value) => value,
    JsonNumber(:final value) => value,
    JsonString(:final value) => value,
    JsonArray(:final elements) => <Object?>[
        for (final element in elements)
          _toNativeValue(element, depth + 1, budget),
      ],
    JsonObject(:final pairs) => LinkedHashMap<String, Object?>.fromEntries(
        pairs.entries.map((e) {
          budget.visit();
          return MapEntry<String, Object?>(
            e.key,
            _toNativeValue(e.value, depth + 1, budget),
          );
        }),
      ),
  };
}

/// Converts a [JsonValue] into fresh mutable native Dart objects.
///
/// Enforces [maxNestingDepth] and [maxVisitedNodes] so shared-reference
/// `JsonArray`/`JsonObject` DAGs cannot exhaust memory or stack frames.
Object? jsonValueToNative(JsonValue value) =>
    _toNativeValue(value, 0, _VisitBudget());
