import 'package:coding_adventures_dartmouth_basic_lexer/dartmouth_basic_lexer.dart'
    show tokenizeDartmouthBasic;
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';

import '_grammar.dart' as g_basic;
import 'constants.dart';
import 'errors.dart';

ParserGrammar loadDartmouthBasicParserGrammar() => g_basic.parserGrammar;

bool _isHighSurrogate(int unit) =>
    unit >= highSurrogateStart && unit <= highSurrogateEnd;

bool _isLowSurrogate(int unit) =>
    unit >= lowSurrogateStart && unit <= lowSurrogateEnd;

void _validateSource(String source) {
  if (source.length > maxSourceLength) {
    throw const DartmouthBasicParseException.sourceTooLarge();
  }
  var index = 0;
  while (index < source.length) {
    final unit = source.codeUnitAt(index);
    if (_isHighSurrogate(unit)) {
      if (index + 1 >= source.length ||
          !_isLowSurrogate(source.codeUnitAt(index + 1))) {
        throw const DartmouthBasicParseException.invalidSurrogates();
      }
      index += 2;
    } else if (_isLowSurrogate(unit)) {
      throw const DartmouthBasicParseException.invalidSurrogates();
    } else {
      index += 1;
    }
  }
}

List<Token> _tokenizeValidated(String source) {
  _validateSource(source);
  try {
    return tokenizeDartmouthBasic(source);
  } on LexerError {
    throw const DartmouthBasicParseException.lexicalError();
  }
}

void _validateTokens(List<Token> tokens) {
  if (tokens.length > maxTokenCount) {
    throw const DartmouthBasicParseException.tokenCountExceeded();
  }

  var parenDepth = 0;
  var caretChain = 0;
  var minusChain = 0;
  var prevWasExprValue = false;
  var atLineStart = true;
  final caretStack = <int>[];

  for (final token in tokens) {
    final type = token.type;
    if (type == tokenTypeNewline) {
      if (atLineStart) {
        throw const DartmouthBasicParseException.syntaxError();
      }
      caretChain = 0;
      minusChain = 0;
      prevWasExprValue = false;
      atLineStart = true;
      continue;
    }
    if (type != tokenTypeEof) {
      atLineStart = false;
    }
    if (type == tokenTypeLParen) {
      caretStack.add(caretChain);
      caretChain = 0;
      minusChain = 0;
      prevWasExprValue = false;
      parenDepth += 1;
      if (parenDepth > maxNestingDepth) {
        throw const DartmouthBasicParseException.nestingTooDeep();
      }
    } else if (type == tokenTypeRParen) {
      minusChain = 0;
      if (parenDepth > 0) {
        parenDepth -= 1;
        caretChain = caretStack.removeLast();
      } else {
        caretChain = 0;
      }
      prevWasExprValue = true;
    } else if (type == tokenTypeCaret) {
      minusChain = 0;
      caretChain += 1;
      prevWasExprValue = false;
      if (parenDepth + caretChain > maxNestingDepth) {
        throw const DartmouthBasicParseException.nestingTooDeep();
      }
    } else if (type == tokenTypeMinus) {
      if (prevWasExprValue) {
        caretChain = 0;
        minusChain = 0;
      } else {
        minusChain += 1;
        if (parenDepth + caretChain + minusChain > maxNestingDepth) {
          throw const DartmouthBasicParseException.nestingTooDeep();
        }
      }
      prevWasExprValue = false;
    } else if (exprAtomTokenTypes.contains(type)) {
      minusChain = 0;
      prevWasExprValue = true;
    } else if (type != tokenTypeEof) {
      caretChain = 0;
      minusChain = 0;
      prevWasExprValue = false;
    }
  }
}

List<Token> _prepareTokens(List<Token> tokens) {
  _validateTokens(tokens);
  return List<Token>.unmodifiable(tokens);
}

class DartmouthBasicParser {
  DartmouthBasicParser(
    String source, {
    this.options,
  }) : tokens = _prepareTokens(_tokenizeValidated(source));

  DartmouthBasicParser.fromTokens(
    List<Token> tokens, {
    this.options,
  }) : tokens = _prepareTokens(tokens);

  final List<Token> tokens;
  final GrammarParserOptions? options;

  ASTNode parse() {
    final grammar = loadDartmouthBasicParserGrammar();
    final parser = GrammarParser(tokens, grammar, options: options);
    try {
      return parser.parse();
    } on GrammarDepthExceededError {
      throw const DartmouthBasicParseException.nestingTooDeep();
    } on GrammarParseError {
      throw const DartmouthBasicParseException.syntaxError();
    } on StackOverflowError {
      throw const DartmouthBasicParseException.nestingTooDeep();
    }
  }
}

ASTNode parseDartmouthBasic(
  String source, {
  GrammarParserOptions? options,
}) =>
    DartmouthBasicParser(source, options: options).parse();

ASTNode parseDartmouthBasicTokens(
  List<Token> tokens, {
  GrammarParserOptions? options,
}) =>
    DartmouthBasicParser.fromTokens(tokens, options: options).parse();

DartmouthBasicParser createDartmouthBasicParser(
  String source, {
  GrammarParserOptions? options,
}) =>
    DartmouthBasicParser(source, options: options);

DartmouthBasicParser createDartmouthBasicParserFromTokens(
  List<Token> tokens, {
  GrammarParserOptions? options,
}) =>
    DartmouthBasicParser.fromTokens(tokens, options: options);
