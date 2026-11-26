import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_lexer/lexer.dart';

import 'ast.dart';

typedef GrammarPreParseHook = List<Token> Function(List<Token> tokens);
typedef GrammarPostParseHook = ASTNode Function(ASTNode ast);
typedef ASTNodeTransform = ASTNode? Function(ASTNode node, ASTNode? parent);

class GrammarParserOptions {
  const GrammarParserOptions(
      {this.trace = false, this.traceWriter, this.maxDepth});

  final bool trace;
  final void Function(String message)? traceWriter;

  /// Maximum permitted `_parseRule` recursion depth. `null` (the
  /// default) leaves the parser uncapped, mirroring the reference
  /// opt-in guard: deep `(((…)))` nesting recurses once per rule call
  /// and can overflow the native thread stack — an uncatchable
  /// process abort in the reference (a `StackOverflowError` here) —
  /// before any `Result`-returning entry point reports anything.
  /// Lanes that face untrusted input must set this.
  final int? maxDepth;
}

class ASTVisitor {
  const ASTVisitor({this.enter, this.leave});

  final ASTNodeTransform? enter;
  final ASTNodeTransform? leave;
}

class GrammarParseError implements Exception {
  GrammarParseError(this.message, [this.token]);

  final String message;
  final Token? token;

  @override
  String toString() {
    if (token == null) {
      return 'Parse error: $message';
    }
    return 'Parse error at ${token!.line}:${token!.column}: $message';
  }
}

class _MemoEntry {
  const _MemoEntry({
    required this.children,
    required this.endPos,
    required this.ok,
    this.isSeed = false,
  });

  final List<Object>? children;
  final int endPos;
  final bool ok;

  /// True while the rule is still being computed at this position
  /// (the left-recursion guard): re-entry fails fast instead of
  /// re-parsing. Unlike completed entries (including memoized
  /// failures), seeds are NEVER dropped by split/undo invalidation —
  /// dropping one would let a re-entrant rule re-expand instead of
  /// failing, exploding exponentially (or overflowing the stack) on
  /// cyclic grammars. The reference keeps this guard in a separate
  /// `in_progress` set for the same reason.
  final bool isSeed;
}

/// A point in the parse that [_restoreTo] can roll back to: both the
/// token cursor and how much of the angle-bracket split undo log had
/// been written, captured together so one call undoes both in
/// lockstep.
class _Checkpoint {
  const _Checkpoint(this.pos, this.undoLen);

  final int pos;
  final int undoLen;
}

class GrammarParser {
  GrammarParser(
    List<Token> tokens,
    this.grammar, {
    GrammarParserOptions? options,
  })  : _tokens = List<Token>.from(tokens),
        _trace = options?.trace ?? false,
        _traceWriter = options?.traceWriter,
        _maxDepth = options?.maxDepth {
    for (var index = 0; index < grammar.rules.length; index++) {
      final rule = grammar.rules[index];
      _rules[rule.name] = rule;
      _ruleIndex[rule.name] = index;
    }
    _newlinesSignificant = _grammarReferencesNewline();
  }

  List<Token> _tokens;
  final ParserGrammar grammar;
  final Map<String, GrammarRule> _rules = <String, GrammarRule>{};
  final Map<String, int> _ruleIndex = <String, int>{};
  final Map<String, _MemoEntry> _memo = <String, _MemoEntry>{};

  /// Undo log for in-place token mutations performed by
  /// angle-bracket splitting (nested-generic `>>`/`>>>` closers):
  /// `(pos, token_that_was_at_pos_before_this_mutation)`, pushed in
  /// chronological order. Every backtracking site pairs its cursor
  /// snapshot/restore with a snapshot/restore of this log via
  /// [_checkpoint]/[_restoreTo], so an abandoned attempt that
  /// triggered a split leaves no trace. Entries are LIFO, so
  /// restoring unwinds layered splits at the same position (e.g.
  /// `>>>` split once into `>` + `>>`, then that `>>` split again)
  /// in reverse order.
  final List<(int, Token)> _splitUndoLog = <(int, Token)>[];

  /// Rules that can (transitively) invoke themselves without consuming
  /// input first. Only these run the seed-growing retry loop in
  /// [_parseRuleInner]: for every other rule the retry provably
  /// replays the first match identically, so skipping it returns the
  /// same tree faster — and, crucially, without rewinding (and
  /// memo-invalidating) token splits the first match made, which
  /// would otherwise compound per nesting level on split-heavy
  /// input. Computed once per grammar; conservative
  /// over-approximation is always sound (it just keeps the loop).
  late final Set<String> _leftRecursiveRules = _computeLeftRecursiveRules();
  final bool _trace;
  final void Function(String message)? _traceWriter;
  final List<GrammarPreParseHook> _preParseHooks = <GrammarPreParseHook>[];
  final List<GrammarPostParseHook> _postParseHooks = <GrammarPostParseHook>[];

  late final bool _newlinesSignificant;
  int _position = 0;
  int _furthestPos = 0;
  final List<String> _furthestExpected = <String>[];
  final int? _maxDepth;
  int _depth = 0;
  bool _depthExceeded = false;

  bool get newlinesSignificant => _newlinesSignificant;

  void addPreParse(GrammarPreParseHook hook) {
    _preParseHooks.add(hook);
  }

  void addPostParse(GrammarPostParseHook hook) {
    _postParseHooks.add(hook);
  }

  ASTNode parse() {
    if (_preParseHooks.isNotEmpty) {
      var mutableTokens = List<Token>.from(_tokens);
      for (final hook in _preParseHooks) {
        mutableTokens = hook(mutableTokens);
      }
      _tokens = mutableTokens;
    }

    if (grammar.rules.isEmpty) {
      throw GrammarParseError('Grammar has no rules');
    }

    final entryRule = grammar.rules.first;
    final result = _parseRule(entryRule.name);
    if (result == null) {
      final token = _current();
      // A depth-cap refusal takes priority over the generic
      // furthest-failure message: the parse did not fail because the
      // input was syntactically wrong, but because it nested deeper
      // than we are willing to recurse.
      if (_depthExceeded) {
        throw GrammarParseError(
          'input nests deeper than the supported limit ($_maxDepth)',
          token,
        );
      }
      if (_furthestExpected.isNotEmpty) {
        final furthestToken = _furthestToken(token);
        throw GrammarParseError(
          'Expected ${_furthestExpected.join(' or ')}, got '
          '${_quoted(furthestToken.value)}',
          furthestToken,
        );
      }
      throw GrammarParseError('Failed to parse', token);
    }

    while (_position < _tokens.length && _current().type == 'NEWLINE') {
      _position += 1;
    }

    if (_position < _tokens.length && _current().type != 'EOF') {
      final token = _current();
      if (_furthestExpected.isNotEmpty && _furthestPos > _position) {
        final furthestToken = _furthestToken(token);
        throw GrammarParseError(
          'Expected ${_furthestExpected.join(' or ')}, got '
          '${_quoted(furthestToken.value)}',
          furthestToken,
        );
      }
      throw GrammarParseError(
        'Unexpected token: ${_quoted(token.value)}',
        token,
      );
    }

    var ast = result;
    for (final hook in _postParseHooks) {
      ast = hook(ast);
    }
    return ast;
  }

  Token _current() {
    if (_position < _tokens.length) {
      return _tokens[_position];
    }
    return _tokens.last;
  }

  void _recordFailure(String expected) {
    if (_position > _furthestPos) {
      _furthestPos = _position;
      _furthestExpected
        ..clear()
        ..add(expected);
      return;
    }
    if (_position == _furthestPos && !_furthestExpected.contains(expected)) {
      _furthestExpected.add(expected);
    }
  }

  Token _furthestToken(Token fallback) {
    if (_furthestPos < _tokens.length) {
      return _tokens[_furthestPos];
    }
    return fallback;
  }

  bool _grammarReferencesNewline() {
    for (final rule in grammar.rules) {
      if (_elementReferencesNewline(rule.body)) {
        return true;
      }
    }
    return false;
  }

  bool _elementReferencesNewline(GrammarElement element) {
    if (element is RuleReference) {
      return element.isToken && element.name == 'NEWLINE';
    }
    if (element is Sequence) {
      return element.elements.any(_elementReferencesNewline);
    }
    if (element is Alternation) {
      return element.choices.any(_elementReferencesNewline);
    }
    if (element is Repetition) {
      return _elementReferencesNewline(element.element);
    }
    if (element is Optional) {
      return _elementReferencesNewline(element.element);
    }
    if (element is Group) {
      return _elementReferencesNewline(element.element);
    }
    if (element is PositiveLookahead) {
      return _elementReferencesNewline(element.element);
    }
    if (element is NegativeLookahead) {
      return _elementReferencesNewline(element.element);
    }
    if (element is OneOrMoreRepetition) {
      return _elementReferencesNewline(element.element);
    }
    if (element is SeparatedRepetition) {
      return _elementReferencesNewline(element.element) ||
          _elementReferencesNewline(element.separator);
    }
    return false;
  }

  /// Snapshot the current token cursor and angle-bracket-split
  /// undo-log length. Pair with [_restoreTo] at every point this
  /// engine backtracks so an abandoned attempt undoes everything it
  /// touched, not just [_position].
  _Checkpoint _checkpoint() => _Checkpoint(_position, _splitUndoLog.length);

  /// Roll back to a [_Checkpoint]: restores [_position] and reverts
  /// any angle-bracket-run token splits performed since the
  /// checkpoint was taken, in reverse (LIFO) order — so a reverted
  /// split gets the same memo-invalidation treatment a forward split
  /// does (an entry memoized *while* the token was in its split
  /// state is just as stale, in the opposite direction, once the
  /// split is undone). Invalidates once against the minimum touched
  /// position instead of scanning once per popped entry.
  void _restoreTo(_Checkpoint checkpoint) {
    int? minTouchedPos;
    while (_splitUndoLog.length > checkpoint.undoLen) {
      final (pos, original) = _splitUndoLog.removeLast();
      _tokens[pos] = original;
      minTouchedPos =
          minTouchedPos == null || pos < minTouchedPos ? pos : minTouchedPos;
    }
    final touched = minTouchedPos;
    if (touched != null) {
      _memo.removeWhere(
          (key, entry) => entry.endPos >= touched && !entry.isSeed);
    }
    _position = checkpoint.pos;
  }

  /// Overwrite the token at [pos], and invalidate every memoized rule
  /// result whose completed parse could have read [pos] — used when
  /// performing an angle-bracket split ([_matchTokenReference]).
  ///
  /// An entry with `endPos == pos` is dropped too (not just `>`):
  /// a rule whose own *last* step was itself a split has
  /// `endPos == pos` (splits deliberately do not advance [_position])
  /// yet did partially consume the token at [pos], and the entry
  /// does not record that — so equality must mean "might have".
  /// A full memo clear here would be an algorithmic-complexity DoS
  /// vector (the table grows with file length); invalidating only
  /// entries spanning [pos] keeps the cost bounded.
  void _setTokenAndInvalidateMemo(int pos, Token newToken) {
    _tokens[pos] = newToken;
    _memo.removeWhere((key, entry) => entry.endPos >= pos && !entry.isSeed);
  }

  /// The names of rules that can reach themselves without consuming
  /// input (directly or transitively), via a nullability fixpoint
  /// plus left-corner closure. Conservative: anything uncertain
  /// counts as left-recursive, which only keeps the retry loop.
  Set<String> _computeLeftRecursiveRules() {
    final nullable = <String, bool>{
      for (final name in _rules.keys) name: false,
    };
    var changed = true;
    while (changed) {
      changed = false;
      for (final entry in _rules.entries) {
        if (!nullable[entry.key]! &&
            _elementNullable(entry.value.body, nullable)) {
          nullable[entry.key] = true;
          changed = true;
        }
      }
    }
    var corners = <String, Set<String>>{
      for (final name in _rules.keys) name: <String>{},
    };
    for (final entry in _rules.entries) {
      corners[entry.key]!.addAll(_directCorners(entry.value.body, nullable));
    }
    changed = true;
    while (changed) {
      changed = false;
      for (final name in _rules.keys) {
        final closure = <String>{...corners[name]!};
        for (final corner in corners[name]!.toList()) {
          final sub = corners[corner];
          if (sub != null) closure.addAll(sub);
        }
        if (closure.length != corners[name]!.length) {
          corners[name] = closure;
          changed = true;
        }
      }
    }
    return {
      for (final name in _rules.keys)
        if (corners[name]!.contains(name)) name,
    };
  }

  /// Whether [element] can match the empty string, consulting the
  /// current [nullable] fixpoint for rule references.
  bool _elementNullable(GrammarElement element, Map<String, bool> nullable) {
    if (element is Optional) return true;
    if (element is Repetition) return true;
    if (element is PositiveLookahead || element is NegativeLookahead) {
      return true;
    }
    if (element is Sequence) {
      return element.elements.every((e) => _elementNullable(e, nullable));
    }
    if (element is Alternation) {
      return element.choices.any((c) => _elementNullable(c, nullable));
    }
    if (element is Group) return _elementNullable(element.element, nullable);
    if (element is OneOrMoreRepetition) {
      return _elementNullable(element.element, nullable);
    }
    if (element is SeparatedRepetition) {
      return !element.atLeastOne || _elementNullable(element.element, nullable);
    }
    if (element is RuleReference) {
      if (element.isToken) return false;
      return nullable[element.name] ?? false;
    }
    return false;
  }

  /// Rules that can appear leftmost in a match of [element].
  Set<String> _directCorners(
      GrammarElement element, Map<String, bool> nullable) {
    if (element is RuleReference) {
      return element.isToken ? <String>{} : <String>{element.name};
    }
    if (element is Sequence) {
      final out = <String>{};
      for (final sub in element.elements) {
        out.addAll(_directCorners(sub, nullable));
        if (!_elementNullable(sub, nullable)) break;
      }
      return out;
    }
    if (element is Alternation) {
      return {
        for (final choice in element.choices)
          ..._directCorners(choice, nullable),
      };
    }
    if (element is Group) return _directCorners(element.element, nullable);
    if (element is Optional) return _directCorners(element.element, nullable);
    if (element is Repetition) {
      return _directCorners(element.element, nullable);
    }
    if (element is OneOrMoreRepetition) {
      return _directCorners(element.element, nullable);
    }
    if (element is SeparatedRepetition) {
      final out = _directCorners(element.element, nullable);
      if (_elementNullable(element.element, nullable)) {
        out.addAll(_directCorners(element.separator, nullable));
      }
      return out;
    }
    if (element is PositiveLookahead) {
      return _directCorners(element.element, nullable);
    }
    if (element is NegativeLookahead) {
      return _directCorners(element.element, nullable);
    }
    return <String>{};
  }

  ASTNode? _parseRule(String ruleName) {
    final maxDepth = _maxDepth;
    if (maxDepth != null && _depth >= maxDepth) {
      // Refuse to descend further. Mark the refusal so `parse()` can
      // emit a precise message, and record a failure at the current
      // position so any surrounding furthest-failure logic stays sane.
      // The check sits outside the memo lookup, so memoized hits count
      // too — exactly like the reference.
      _depthExceeded = true;
      _recordFailure('input within the supported nesting limit');
      return null;
    }
    _depth++;
    try {
      return _parseRuleInner(ruleName);
    } finally {
      _depth--;
    }
  }

  ASTNode? _parseRuleInner(String ruleName) {
    final rule = _rules[ruleName];
    if (rule == null) {
      return null;
    }

    final idx = _ruleIndex[ruleName];
    if (idx != null) {
      final key = '$idx,$_position';
      final cached = _memo[key];
      if (cached != null) {
        _position = cached.endPos;
        if (!cached.ok) {
          return null;
        }
        return _createNode(ruleName, cached.children!);
      }
    }

    final startCheckpoint = _checkpoint();
    final startPos = startCheckpoint.pos;
    if (idx != null) {
      final key = '$idx,$startPos';
      _memo[key] =
          _MemoEntry(children: null, endPos: startPos, ok: false, isSeed: true);
    }

    if (_trace) {
      final token = _current();
      _emitTrace(
        "[TRACE] rule '$ruleName' at token $startPos "
        "(${token.type} ${_quoted(token.value)}) -> ",
        newline: false,
      );
    }

    var children = _matchElement(rule.body);

    if (_trace) {
      _emitTrace(children != null ? 'match' : 'fail');
    }

    if (idx != null) {
      final key = '$idx,$startPos';
      if (children != null) {
        _memo[key] = _MemoEntry(
          children: List<Object>.unmodifiable(children),
          endPos: _position,
          ok: true,
        );
      } else {
        _memo[key] = _MemoEntry(children: null, endPos: _position, ok: false);
      }

      // Seed-growing retry: only left-recursive rules can match
      // further by consulting the seed, so only they re-match. Every
      // other rule would replay the first match identically while
      // pointlessly rewinding (and memo-invalidating) its splits.
      if (children != null && _leftRecursiveRules.contains(ruleName)) {
        while (true) {
          final previousEnd = _position;
          final previousCheckpoint = _checkpoint();
          _restoreTo(startCheckpoint);
          _memo[key] = _MemoEntry(
            children: List<Object>.unmodifiable(children!),
            endPos: previousEnd,
            ok: true,
          );
          final newChildren = _matchElement(rule.body);
          if (newChildren == null || _position <= previousEnd) {
            _restoreTo(previousCheckpoint);
            _memo[key] = _MemoEntry(
              children: List<Object>.unmodifiable(children),
              endPos: previousEnd,
              ok: true,
            );
            break;
          }
          children = newChildren;
        }
      }
    }

    if (children == null) {
      _restoreTo(startCheckpoint);
      _recordFailure(ruleName);
      return null;
    }

    return _createNode(ruleName, children);
  }

  ASTNode _createNode(String ruleName, List<Object> children) {
    final position = _computeNodePosition(children);
    return ASTNode(
      ruleName: ruleName,
      children: children,
      startLine: position?.startLine,
      startColumn: position?.startColumn,
      endLine: position?.endLine,
      endColumn: position?.endColumn,
    );
  }

  List<Object>? _matchElement(GrammarElement element) {
    final savedCheckpoint = _checkpoint();

    if (element is Sequence) {
      final children = <Object>[];
      for (final subElement in element.elements) {
        final result = _matchElement(subElement);
        if (result == null) {
          _restoreTo(savedCheckpoint);
          return null;
        }
        children.addAll(result);
      }
      return children;
    }

    if (element is Alternation) {
      for (final choice in element.choices) {
        _restoreTo(savedCheckpoint);
        final result = _matchElement(choice);
        if (result != null) {
          return result;
        }
      }
      _restoreTo(savedCheckpoint);
      return null;
    }

    if (element is Repetition) {
      final children = <Object>[];
      while (true) {
        final repetitionCheckpoint = _checkpoint();
        final result = _matchElement(element.element);
        if (result == null) {
          _restoreTo(repetitionCheckpoint);
          break;
        }
        children.addAll(result);
      }
      return children;
    }

    if (element is Optional) {
      final result = _matchElement(element.element);
      return result ?? <Object>[];
    }

    if (element is Group) {
      return _matchElement(element.element);
    }

    if (element is RuleReference) {
      if (element.isToken) {
        return _matchTokenReference(element.name);
      }
      final node = _parseRule(element.name);
      if (node == null) {
        _restoreTo(savedCheckpoint);
        return null;
      }
      return <Object>[node];
    }

    if (element is Literal) {
      var token = _current();
      if (!_newlinesSignificant) {
        while (token.type == 'NEWLINE') {
          _position += 1;
          token = _current();
        }
      }
      if (token.value == element.value) {
        _position += 1;
        return <Object>[token];
      }
      _recordFailure(_quoted(element.value));
      return null;
    }

    if (element is PositiveLookahead) {
      final result = _matchElement(element.element);
      _restoreTo(savedCheckpoint);
      return result != null ? <Object>[] : null;
    }

    if (element is NegativeLookahead) {
      final result = _matchElement(element.element);
      _restoreTo(savedCheckpoint);
      return result == null ? <Object>[] : null;
    }

    if (element is OneOrMoreRepetition) {
      final first = _matchElement(element.element);
      if (first == null) {
        _restoreTo(savedCheckpoint);
        return null;
      }
      final children = <Object>[...first];
      while (true) {
        final repetitionCheckpoint = _checkpoint();
        final result = _matchElement(element.element);
        if (result == null) {
          _restoreTo(repetitionCheckpoint);
          break;
        }
        children.addAll(result);
      }
      return children;
    }

    if (element is SeparatedRepetition) {
      final first = _matchElement(element.element);
      if (first == null) {
        _restoreTo(savedCheckpoint);
        return element.atLeastOne ? null : <Object>[];
      }
      final children = <Object>[...first];
      while (true) {
        final separatorCheckpoint = _checkpoint();
        final separator = _matchElement(element.separator);
        if (separator == null) {
          _restoreTo(separatorCheckpoint);
          break;
        }
        final next = _matchElement(element.element);
        if (next == null) {
          _restoreTo(separatorCheckpoint);
          break;
        }
        children
          ..addAll(separator)
          ..addAll(next);
      }
      return children;
    }

    return null;
  }

  List<Object>? _matchTokenReference(String expectedType) {
    var token = _current();
    if (!_newlinesSignificant && expectedType != 'NEWLINE') {
      while (token.type == 'NEWLINE') {
        _position += 1;
        token = _current();
      }
    }

    if (token.type == expectedType) {
      _position += 1;
      return <Object>[token];
    }

    // Contextual token-splitting for nested generic-argument-list
    // closers (`Map<String, List<Integer>>`, `Box<Box<Box<T>>>`).
    // Only reached when the exact-match check above already failed,
    // and only fires for the specific (expected `GREATER_THAN`,
    // actual `RIGHT_SHIFT`/`UNSIGNED_RIGHT_SHIFT`) pairing, so
    // grammars that don't use this exact C-family token-naming
    // convention never take this branch at all.
    // `_position < _tokens.length` guards a latent panic: once the
    // cursor runs past the end of the token stream, [_current]
    // *reads* the last token without moving there — but a split
    // needs to *write* the remainder back to wherever [token]
    // actually lives, and indexing with the raw, out-of-range
    // position would throw.
    if (_position < _tokens.length) {
      final split = splitAngleBracketRun(token, expectedType);
      if (split != null) {
        final (consumed, remainder) = split;
        final splitPos = _position;
        // Record the pre-split token so a backtrack that abandons
        // whatever is currently being attempted can undo this
        // mutation via [_restoreTo]. Without this, a failed
        // Alternation arm or a lookahead predicate that triggers a
        // split would leave the mutated (shorter) token behind for a
        // sibling attempt that expects the original merged `>>`/`>>>`
        // shape, silently corrupting an otherwise-unrelated parse.
        _splitUndoLog.add((splitPos, token));
        _setTokenAndInvalidateMemo(splitPos, remainder);
        return <Object>[consumed];
      }
    }

    _recordFailure(expectedType);
    return null;
  }

  void _emitTrace(String message, {bool newline = true}) {
    if (!_trace) {
      return;
    }
    final text = newline ? message : message;
    if (_traceWriter != null) {
      _traceWriter!(newline ? '$text\n' : text);
    }
  }
}

/// Split a merged angle-bracket run token into the one `>`
/// [expectedType] wants plus the remainder, or return null when no
/// split applies.
///
/// Only fires when [expectedType] is `GREATER_THAN` and [token] is a
/// `RIGHT_SHIFT` (`>>` → `>` + `GREATER_THAN` remainder) or
/// `UNSIGNED_RIGHT_SHIFT` (`>>>` → `>` + `RIGHT_SHIFT` remainder).
/// The consumed token keeps [token]'s own flags (it starts where
/// [token] did); the remainder starts mid-token with clean flags.
/// (Once the `Token.cv` stack lands, both halves must also forward
/// [token]'s cv id unchanged — tracked follow-up.)
///
/// Defensive: only splits a token whose value is genuinely a bare
/// run of `>` characters of length ≥ 2 — any other shape falls
/// through to the normal "no match" path instead of guessing.
(Token, Token)? splitAngleBracketRun(Token token, String expectedType) {
  if (expectedType != 'GREATER_THAN') return null;
  final String remainderType;
  switch (token.type) {
    case 'RIGHT_SHIFT':
      remainderType = 'GREATER_THAN';
    case 'UNSIGNED_RIGHT_SHIFT':
      remainderType = 'RIGHT_SHIFT';
    default:
      return null;
  }
  if (token.value.length < 2 ||
      !token.value.codeUnits.every((c) => c == 0x3E /* > */)) {
    return null;
  }
  final consumed = Token(
    type: 'GREATER_THAN',
    value: '>',
    line: token.line,
    column: token.column,
    flags: token.flags,
  );
  final remainder = Token(
    type: remainderType,
    value: token.value.substring(1),
    line: token.line,
    column: token.column + 1,
  );
  return (consumed, remainder);
}

class _NodePosition {
  const _NodePosition({
    required this.startLine,
    required this.startColumn,
    required this.endLine,
    required this.endColumn,
  });

  final int startLine;
  final int startColumn;
  final int endLine;
  final int endColumn;
}

_NodePosition? _computeNodePosition(List<Object> children) {
  final first = _findFirstToken(children);
  final last = _findLastToken(children);
  if (first == null || last == null) {
    return null;
  }
  return _NodePosition(
    startLine: first.line,
    startColumn: first.column,
    endLine: last.line,
    endColumn: last.column,
  );
}

Token? _findFirstToken(List<Object> children) {
  for (final child in children) {
    if (child is ASTNode) {
      final token = _findFirstToken(child.children);
      if (token != null) {
        return token;
      }
      continue;
    }
    if (child is Token) {
      return child;
    }
  }
  return null;
}

Token? _findLastToken(List<Object> children) {
  for (var index = children.length - 1; index >= 0; index -= 1) {
    final child = children[index];
    if (child is ASTNode) {
      final token = _findLastToken(child.children);
      if (token != null) {
        return token;
      }
      continue;
    }
    if (child is Token) {
      return child;
    }
  }
  return null;
}

ASTNode walkAST(ASTNode node, ASTVisitor visitor) {
  return _walkNode(node, null, visitor);
}

ASTNode _walkNode(ASTNode node, ASTNode? parent, ASTVisitor visitor) {
  var current = visitor.enter?.call(node, parent) ?? node;

  var childrenChanged = false;
  final newChildren = <Object>[];
  for (final child in current.children) {
    if (child is ASTNode) {
      final walked = _walkNode(child, current, visitor);
      if (walked != child) {
        childrenChanged = true;
      }
      newChildren.add(walked);
      continue;
    }
    newChildren.add(child);
  }

  if (childrenChanged) {
    current = current.copyWith(children: newChildren);
  }

  return visitor.leave?.call(current, parent) ?? current;
}

List<ASTNode> findNodes(ASTNode node, String ruleName) {
  final results = <ASTNode>[];
  walkAST(
    node,
    ASTVisitor(
      enter: (current, _) {
        if (current.ruleName == ruleName) {
          results.add(current);
        }
        return null;
      },
    ),
  );
  return results;
}

List<Token> collectTokens(ASTNode node, {String? type}) {
  final results = <Token>[];

  void walk(ASTNode current) {
    for (final child in current.children) {
      if (child is ASTNode) {
        walk(child);
      } else if (child is Token) {
        if (type == null || child.type == type) {
          results.add(child);
        }
      }
    }
  }

  walk(node);
  return results;
}

String _quoted(String value) => '"$value"';
