/// Automatic Semicolon Insertion (ASI) — the `}` / end-of-input
/// rule (Rule 2) and the line-terminator rule (Rule 1).
///
/// ECMAScript lets you omit many statement-ending semicolons; the
/// grammar spells `SEMICOLON` as a required terminal, so
/// semicolon-light source would fail and the whole program would
/// degrade. ASI closes that gap by retry-on-parse-error: a `;` is
/// inserted only when parsing genuinely failed for lack of one, so
/// ASI is a no-op on any input that already parses.
///
/// Two ASI rules plus the restricted-production pre-pass (Rule 3,
/// which must run proactively because its bad inputs parse
/// successfully into the wrong tree). See the reference module docs
/// for the full rationale.
library;

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;

import '_grammar.dart' as grammar_data;

/// The recursion-depth guard opted into for every parse here. The
/// engine is unbounded by default; 128 trips a clean, recoverable
/// error well below the overflow point (mirrors the reference
/// engine's `DEFAULT_MAX_RULE_DEPTH`, which Dart does not define).
const int maxRuleDepth = 128;

/// Parse [tokens] with Phase-1 ASI applied.
///
/// Returns the parsed tree, or the final [GrammarParseError] if the
/// program cannot be parsed even with `}`/EOF semicolons supplied.
ASTNode parseWithAsi(List<Token> tokens, EsVersion version) =>
    parseWithAsiTracked(tokens, version).$1;

/// Where ASI inserts semicolons into [tokens].
///
/// Runs exactly the same algorithm as [parseWithAsi] and returns, in
/// ascending order, the index in [tokens] *before which* each
/// synthetic `;` goes. Two insertions before the same token report
/// that index twice; an index equal to `tokens.length` means the end
/// of the stream. Throws exactly when [parseWithAsi] does.
List<int> asiInsertionPoints(List<Token> tokens, EsVersion version) {
  final record = parseWithAsiTracked(tokens, version).$2;
  return insertionPoints(record);
}

/// Where the restricted-production rule alone inserts semicolons,
/// without parsing. Same index convention as [asiInsertionPoints].
List<int> restrictedInsertionPoints(List<Token> tokens) {
  final record = forceRestrictedSemicolons(tokens).$2;
  return insertionPoints(record);
}

/// Turn a parallel "is this final token original?" record into the
/// input indices *before which* each synthetic `;` goes.
List<int> insertionPoints(List<bool> original) {
  var seen = 0;
  final points = <int>[];
  for (final isOriginal in original) {
    if (isOriginal) {
      seen += 1;
    } else {
      points.add(seen);
    }
  }
  return points;
}

/// [parseWithAsi] plus a record of which final tokens are original
/// (`true`) and which are ASI-synthesized (`false`), kept parallel
/// to the token vector through every insertion.
///
/// Public-in-src for white-box tests (the reference keeps it
/// private but tests it in-crate); not barreled.
(ASTNode, List<bool>) parseWithAsiTracked(
    List<Token> tokens, EsVersion version) {
  // EsVersion has exactly the 14 compiled versions; the lookup
  // cannot fail (mirrors the reference's `.expect()`).
  final grammar = grammar_data.parserGrammarFor(version.asStr())!;
  final mutable = tokens.toList(growable: true);

  normalizeMemberAccessKeywords(mutable);
  normalizeStatementBodyLet(mutable);

  // Phase 3 (restricted productions) runs FIRST, as a proactive
  // pre-pass: the offending streams parse successfully into the
  // wrong tree, so the retry-on-error loop below would never see
  // them.
  final forced = forceRestrictedSemicolons(mutable);
  tokens = forced.$1;
  final original = forced.$2;

  // Speculate the certain insertions up front in one linear pass,
  // and leave only the rest to retry. If the speculation doesn't
  // lead to a parse, run the plain algorithm on the unspeculated
  // stream instead. Correctness never rests on the guess.
  final spec = speculateLineSemicolons(tokens, original);
  if (spec.$1.length != tokens.length) {
    try {
      return retryOnError(spec.$1, spec.$2, grammar);
    } on GrammarParseError {
      // Fall through to the plain algorithm.
    }
  }
  return retryOnError(tokens, original, grammar);
}

/// The Rule 1 / Rule 2 retry-on-error loop of [parseWithAsi], over a
/// stream that already went through the pre-passes.
///
/// Public-in-src for white-box tests; not barreled.
(ASTNode, List<bool>) retryOnError(
    List<Token> tokens, List<bool> original, ParserGrammar grammar) {
  // Each insertion adds exactly one token and (when it helps) lets
  // the parser advance past one more `}`/EOF, so the number of
  // useful insertions is bounded by the token count. The `+ 1`
  // covers the final EOF position.
  final maxInsertions = tokens.length + 1;
  // Positions already tried: a recurring failure means the inserted
  // `;` is not making progress, so stop rather than churn.
  final tried = <(int, int)>{};
  // Work budget: each attempt re-parses the whole stream. Cap the
  // total at max(4·n, 200k) token-parses.
  final budget = tokens.length * 4 > 200000 ? tokens.length * 4 : 200000;
  var spent = 0;

  var work = tokens.toList(growable: true);
  var flags = original.toList(growable: true);
  for (var attempt = 0; attempt < maxInsertions; attempt++) {
    spent += work.length;
    try {
      final ast = GrammarParser(work, grammar,
              options: const GrammarParserOptions(maxDepth: maxRuleDepth))
          .parse();
      return (ast, flags);
    } on GrammarParseError catch (e) {
      // A `;` must be among what the parser expected here, or this
      // is not a missing-semicolon situation at all.
      if (!e.message.contains('SEMICOLON')) rethrow;
      // Locate the offending token so we can inspect its
      // predecessor (the line-terminator rule needs it).
      final idx = findTokenIndex(work, e.token);
      if (idx == null) rethrow;
      if (!asiAppliesAt(work, idx)) rethrow;
      if (spent > budget) rethrow;
      final tok = e.token!;
      if (!tried.add((tok.line, tok.column))) rethrow;
      work.insert(idx, syntheticSemicolon(tok));
      flags.insert(idx, false);
    }
  }

  // Budget exhausted (pathological input). Return the final outcome
  // so the caller sees a real error rather than a silent wrong
  // parse. Same opt-in depth guard as the retry loop above.
  final ast = GrammarParser(work, grammar,
          options: const GrammarParserOptions(maxDepth: maxRuleDepth))
      .parse();
  return (ast, flags);
}

/// The five ECMAScript "restricted production" keywords (§12.10.1).
const List<String> restrictedKeywords = [
  'return',
  'throw',
  'break',
  'continue',
  'yield'
];

/// Phase 3 — restricted productions. Scan [tokens] and insert a `;`
/// immediately after any restricted keyword whose *following* token
/// begins on a new line. Also returns, parallel to the output,
/// whether each token is original. See the reference module docs for
/// the four conservative guards.
///
/// Public-in-src for white-box tests; not barreled.
(List<Token>, List<bool>) forceRestrictedSemicolons(List<Token> tokens) {
  // Fast path: a stream with no restricted keyword at all (the
  // common case for expression-heavy minifier input) is returned
  // untouched.
  if (!tokens.any(
      (t) => isRestrictedKeywordToken(t) || isNewlineLedUpdate(t))) {
    return (tokens, List.filled(tokens.length, true, growable: true));
  }

  final openParen = parenTable(tokens);
  final out = <Token>[];
  final original = <bool>[];
  for (var i = 0; i < tokens.length; i++) {
    final tok = tokens[i];
    // Postfix `++`/`--` is a restricted production too:
    // `LeftHandSideExpression [no LineTerminator here] ++`.
    if (isNewlineLedUpdate(tok) &&
        i > 0 &&
        endsExpressionBefore(tokens, openParen, i - 1)) {
      out.add(syntheticSemicolon(tok));
      original.add(false);
    }
    out.add(tok);
    original.add(true);

    if (!isRestrictedKeywordToken(tok)) continue;
    // Guard (2): a property name after `.`/`?.` is not the keyword.
    if (i > 0 && isMemberAccessDot(tokens[i - 1])) continue;
    // Guards (3)+(4): need a next token, on a new line, that
    // actually starts an argument/statement.
    if (i + 1 < tokens.length) {
      final next = tokens[i + 1];
      if (((next.flags ?? 0) & TOKEN_PRECEDED_BY_NEWLINE) != 0 &&
          !endsOrKeysStatement(next)) {
        out.add(syntheticSemicolon(next));
        original.add(false);
      }
    }
  }
  return (out, original);
}

/// Is `tokens[i]` the whole body of a single-statement context: the
/// `)` of an `if`/`for`/`while`/`with` header, `else`, `do` or
/// `label:`?
bool startsStatementBody(
    List<Token> tokens, int i, List<int> openParen) {
  final t = tokens[i];
  return (t.value == ')' && !endsExpressionBefore(tokens, openParen, i)) ||
      (t.type == 'KEYWORD' && (t.value == 'else' || t.value == 'do')) ||
      (t.value == ':' &&
          i >= 1 &&
          tokens[i - 1].type == 'NAME' &&
          (i == 1 ||
              tokens[i - 2].value == ';' ||
              tokens[i - 2].value == '{' ||
              tokens[i - 2].value == '}'));
}

/// A single-statement body is a Statement, never a Declaration, so
/// in `if (c) let⏎x = 1;` the `let` is an ordinary identifier. Demote
/// it from keyword to name here (unless `[` follows). Tokens are
/// immutable, so this replaces the list slot with a retagged copy.
void normalizeStatementBodyLet(List<Token> tokens) {
  final openParen = parenTable(tokens);
  for (var i = 1; i + 1 < tokens.length; i++) {
    if (tokens[i].value == 'let' &&
        tokens[i].type == 'KEYWORD' &&
        tokens[i + 1].value != '[' &&
        startsStatementBody(tokens, i - 1, openParen)) {
      tokens[i] = retag(tokens[i], 'NAME');
    }
  }
}

/// Property names after `.`/`?.` are IdentifierNames (all reserved
/// words included), but the grammar productions specify `DOT NAME`.
/// Normalize them so member accesses on keyword properties parse.
/// Public-in-src for white-box tests; not barreled.
void normalizeMemberAccessKeywords(List<Token> tokens) {
  for (var i = 1; i < tokens.length; i++) {
    if (isMemberAccessDot(tokens[i - 1]) &&
        (tokens[i].type == 'KEYWORD' ||
            tokens[i].value == 'this' ||
            tokens[i].value == 'true' ||
            tokens[i].value == 'false' ||
            tokens[i].value == 'null' ||
            tokens[i].value == 'super')) {
      tokens[i] = retag(tokens[i], 'NAME');
    }
  }
}

/// Copy of [token] with grammar type [type] (Dart tokens are
/// immutable, so normalization replaces rather than mutating). All
/// other fields — including line, column, flags, and cv — carry over
/// unchanged.
Token retag(Token token, String type) => Token(
      type: type,
      value: token.value,
      line: token.line,
      column: token.column,
      flags: token.flags,
      cv: token.cv,
    );

/// A `++`/`--` token with a line terminator before it.
bool isNewlineLedUpdate(Token tok) =>
    (tok.value == '++' || tok.value == '--') &&
    ((tok.flags ?? 0) & TOKEN_PRECEDED_BY_NEWLINE) != 0;

/// Can [tok] be the last token of an expression?
bool canEndExpression(Token tok) {
  if (tok.type == 'NAME') return true;
  if (tok.type == 'NUMBER' || tok.type == 'STRING') return true;
  if (tok.type == 'KEYWORD') {
    switch (tok.value) {
      case 'this':
      case 'true':
      case 'false':
      case 'null':
      case 'super':
      case 'let':
      case 'await':
      case 'yield':
        return true;
      default:
        return false;
    }
  }
  return tok.value == ')' || tok.value == ']' || tok.value == '}';
}

/// Insert, in one linear pass, the line-terminator semicolons that
/// ASI is certain to insert. See the reference docs for the full
/// contract (block detection, the `name :` arrow exception, postfix
/// updates, contextual words).
///
/// Public-in-src for white-box tests; not barreled.
(List<Token>, List<bool>) speculateLineSemicolons(
    List<Token> tokens, List<bool> original) {
  const contextual = [
    'get',
    'set',
    'static',
    'async',
    'of',
    'let',
    'yield',
    'await'
  ];
  const statementStartKeywords = [
    'var',
    'let',
    'const',
    'if',
    'for',
    'while',
    'do',
    'return',
    'throw',
    'function',
    'class',
    'switch',
    'try',
    'break',
    'continue',
    'new',
    'this',
    'typeof',
    'void',
    'delete',
    'true',
    'false',
    'null',
    'debugger',
    'super',
  ];
  bool startsStatementOnly(Token t) {
    if (t.type == 'NAME') {
      return t.value != 'of' && t.value != 'from' && t.value != 'as';
    }
    if (t.type == 'NUMBER' || t.type == 'STRING') return true;
    if (t.type == 'KEYWORD') {
      return statementStartKeywords.contains(t.value);
    }
    return t.value == '++' || t.value == '--';
  }

  final openParen = parenTable(tokens);
  // `}` index → its `{` index, in one pass.
  final openOf = <int, int>{};
  final stack = <int>[];
  for (var i = 0; i < tokens.length; i++) {
    final v = tokens[i].value;
    if (v == '{') {
      stack.add(i);
    } else if (v == '}') {
      if (stack.isNotEmpty) openOf[i] = stack.removeLast();
    }
  }
  bool opensBlock(int o) {
    var currO = o;
    while (true) {
      if (currO == 0) return true;
      final before = tokens[currO - 1];
      switch (before.value) {
        case ')':
        case 'else':
        case 'do':
        case 'try':
        case 'finally':
        case ';':
        case '}':
          return true;
        case '{':
          currO -= 1;
          continue;
        case '=>':
          final t = currO + 2 < tokens.length ? tokens[currO + 2] : null;
          return t == null || t.value != ':';
        case ':':
          if (currO < 2) return false;
          final colonTarget = tokens[currO - 2];
          if (colonTarget.value == 'default') return true;
          // Name, Keyword, or any known (non-aliased) token type —
          // mirrors `type_ == Name || type_name.is_none() || type_ ==
          // Keyword` via the engine's known-name table (which
          // already includes NAME and KEYWORD).
          if (_knownTokenTypes.contains(colonTarget.type)) {
            final idIdx = currO - 2;
            if (idIdx == 0) return true;
            final prev = tokens[idIdx - 1];
            switch (prev.value) {
              case ';':
              case '}':
              case ')':
              case 'else':
              case 'do':
              case ':':
                return true;
              case '{':
                currO = idIdx - 1;
                continue;
              default:
                break;
            }
            if (((colonTarget.flags ?? 0) & TOKEN_PRECEDED_BY_NEWLINE) !=
                0) {
              switch (prev.value) {
                case '=':
                case '(':
                case '[':
                case ',':
                case '?':
                case '+':
                case '-':
                case '*':
                case '/':
                case '%':
                case '!':
                case '~':
                case '&&':
                case '||':
                case '??':
                case '==':
                case '!=':
                case '===':
                case '!==':
                case '<':
                case '>':
                case '<=':
                case '>=':
                case 'return':
                case 'throw':
                case 'typeof':
                case 'void':
                case 'delete':
                  return false;
                default:
                  return true;
              }
            }
          }
          return false;
        default:
          return false;
      }
    }
  }

  bool endsStatementUnterminated(int k) {
    final t = tokens[k];
    return (t.value != '}' &&
            endsExpressionBefore(tokens, openParen, k)) ||
        (t.type == 'KEYWORD' &&
            (t.value == 'break' ||
                t.value == 'continue' ||
                t.value == 'return' ||
                t.value == 'debugger'));
  }

  final out = <Token>[];
  final flags = <bool>[];
  for (var i = 0; i < tokens.length; i++) {
    final tok = tokens[i];
    final open = openOf[i];
    if (tok.value == '}' &&
        i > 0 &&
        open != null &&
        open + 1 < i &&
        opensBlock(open) &&
        endsStatementUnterminated(i - 1)) {
      out.add(syntheticSemicolon(tok));
      flags.add(false);
      out.add(tok);
      flags.add(original[i]);
      continue;
    }
    final letIsStatementBody = i >= 2 &&
        tokens[i - 1].value == 'let' &&
        tokens[i - 1].type != 'STRING' &&
        !isMemberAccessDot(tokens[i - 2]) &&
        startsStatementBody(tokens, i - 2, openParen);
    if (i > 0 &&
        ((tok.flags ?? 0) & TOKEN_PRECEDED_BY_NEWLINE) != 0 &&
        (startsStatementOnly(tok) ||
            (letIsStatementBody && tok.value == '{'))) {
      final prev = tokens[i - 1];
      final prevOpen = i - 1 >= 0 ? openOf[i - 1] : null;
      final endsObjectLiteral = prev.value == '}' &&
          prevOpen != null &&
          !opensBlock(prevOpen) &&
          prevOpen > 0 &&
          const [
            '=',
            '(',
            ',',
            ':',
            '?',
            '[',
            'return',
            '+',
            '-',
            '||',
            '&&',
            '??',
            '!'
          ].contains(tokens[prevOpen - 1].value);
      final postfixUpdate = (prev.value == '++' || prev.value == '--') &&
          i >= 2 &&
          ((tokens[i - 1].flags ?? 0) & TOKEN_PRECEDED_BY_NEWLINE) == 0 &&
          endsExpressionBefore(tokens, openParen, i - 2);
      final isContextual = contextual.contains(prev.value);
      final prevIsProperty =
          i >= 2 && isMemberAccessDot(tokens[i - 2]);
      final isLetWithNonBinding = prev.value == 'let' &&
          prev.type != 'STRING' &&
          !prevIsProperty &&
          tok.value != 'in' &&
          tok.value != 'instanceof' &&
          (tok.value == '++' ||
              tok.value == '--' ||
              tok.type == 'KEYWORD' ||
              tok.type == 'NUMBER' ||
              tok.type == 'STRING');
      if (letIsStatementBody ||
          ((prev.value != '}' &&
                      endsExpressionBefore(tokens, openParen, i - 1)) ||
                  endsObjectLiteral ||
                  postfixUpdate) &&
              (!isContextual || isLetWithNonBinding)) {
        out.add(syntheticSemicolon(tok));
        flags.add(false);
      }
    }
    out.add(tok);
    flags.add(original[i]);
  }
  return (out, flags);
}

/// Does `tokens[k]` end an expression? See the reference docs for
/// the statement-header `)` exception.
bool endsExpressionBefore(
    List<Token> tokens, List<int> openParen, int k) {
  final tok = tokens[k];
  if (k > 0 && isMemberAccessDot(tokens[k - 1])) return true;
  if (!canEndExpression(tok)) return false;
  if (tok.value != ')') return true;
  final j = openParen[k];
  if (j == -1) return true; // unbalanced `)`; not a header we can see
  bool keyword(int i, List<String> words) =>
      tokens[i].type == 'KEYWORD' && words.contains(tokens[i].value);
  bool notProperty(int i) =>
      !(i > 0 && isMemberAccessDot(tokens[i - 1]));
  final header = j > 0 &&
      ((keyword(j - 1, const ['if', 'while', 'for', 'with']) &&
              notProperty(j - 1)) ||
          (tokens[j - 1].value == 'await' &&
              j > 1 &&
              keyword(j - 2, const ['for']) &&
              notProperty(j - 2)));
  return !header;
}

/// For every `)` index, the index of its matching `(`, or -1. (The
/// reference uses `usize::MAX`; Dart has no unsigned max idiom.)
List<int> parenTable(List<Token> tokens) {
  final openParen = List.filled(tokens.length, -1, growable: true);
  final stack = <int>[];
  for (var i = 0; i < tokens.length; i++) {
    final v = tokens[i].value;
    if (v == '(') {
      stack.add(i);
    } else if (v == ')') {
      if (stack.isNotEmpty) openParen[i] = stack.removeLast();
    }
  }
  return openParen;
}

/// Is [tok] one of the restricted keywords, classified as a keyword
/// by the lexer — not a same-spelled identifier?
bool isRestrictedKeywordToken(Token tok) =>
    tok.type == 'KEYWORD' && restrictedKeywords.contains(tok.value);

/// A member-access dot (`.`) or optional chain (`?.`).
bool isMemberAccessDot(Token tok) =>
    tok.value == '.' || tok.value == '?.' || tok.type == 'DOT';

/// Token type names the engine maps to built-in kinds (mirrors
/// `string_to_token_type`): exactly the names whose Rust tokens
/// carry `type_name == None`.
const Set<String> _knownTokenTypes = {
  'NAME',
  'NUMBER',
  'STRING',
  'KEYWORD',
  'PLUS',
  'MINUS',
  'STAR',
  'SLASH',
  'EQUALS',
  'EQUALS_EQUALS',
  'LPAREN',
  'RPAREN',
  'COMMA',
  'COLON',
  'SEMICOLON',
  'LBRACE',
  'RBRACE',
  'LBRACKET',
  'RBRACKET',
  'DOT',
  'BANG',
  'NEWLINE',
  'INDENT',
  'DEDENT',
  'EOF',
};

/// Does [tok] already terminate the statement (`;`, `}`) or mark the
/// keyword as a property key / label (`:`)?
bool endsOrKeysStatement(Token tok) =>
    tok.type == 'SEMICOLON' ||
    tok.type == 'RBRACE' ||
    tok.type == 'COLON' ||
    tok.value == ';' ||
    tok.value == '}' ||
    tok.value == ':';

/// Does an ASI insertion apply *before the token at [idx]* (which
/// the parser rejected while expecting a `SEMICOLON`)? Rule 2 (`}` /
/// EOF) or Rule 1 (preceded by a line terminator).
bool asiAppliesAt(List<Token> tokens, int idx) {
  final off = tokens[idx];
  if (off.type == 'RBRACE' || off.value == '}' || off.type == 'EOF') {
    return true;
  }
  return ((off.flags ?? 0) & TOKEN_PRECEDED_BY_NEWLINE) != 0;
}

/// A synthesized `;` token positioned at the offending token.
/// Synthetic tokens correspond to no source bytes, so they carry no
/// correlation-vector id.
Token syntheticSemicolon(Token offending) => Token(
      type: 'SEMICOLON',
      value: ';',
      line: offending.line,
      column: offending.column,
    );

/// Locate the offending token in the stream by full identity
/// (line, column, type, value) — not position alone, since the
/// synthetic `;` shares the offender's position. Returns the index
/// to insert the synthetic `;` *before*, or null when unlocatable
/// (including a null [offending]).
int? findTokenIndex(List<Token> tokens, Token? offending) {
  if (offending == null) return null;
  for (var i = 0; i < tokens.length; i++) {
    final t = tokens[i];
    if (t.line == offending.line &&
        t.column == offending.column &&
        t.type == offending.type &&
        t.value == offending.value) {
      return i;
    }
  }
  return null;
}
