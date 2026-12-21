import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_lexer/lexer.dart';

import 'ast.dart';

typedef GrammarPreParseHook = List<Token> Function(List<Token> tokens);
typedef GrammarPostParseHook = ASTNode Function(ASTNode ast);
typedef ASTNodeTransform = ASTNode? Function(ASTNode node, ASTNode? parent);

// =============================================================================
// DEPTH LIMITS — bounds on the recursion that the input controls
// =============================================================================
//
// Why there has to be a limit
// ---------------------------
//
// This parser is recursive descent: entering a grammar rule is a Dart call,
// and every rule a rule refers to is another call on top of it. How deep those
// calls go is decided by the *input*, not by the grammar:
//
//     ((((((((((1))))))))))     each "(" re-enters expr -> ... -> primary
//     [[[[[[[[[[1]]]]]]]]]]     each "[" re-enters value -> array -> value
//
// so a hostile token stream a few kilobytes long can ask for more calls than
// the Dart VM's stack holds, and the VM throws `StackOverflowError`. That is
// a denial of service, and an awkward one: a `StackOverflowError` is an
// `Error`, not an `Exception`, it can surface from any frame, and a caller
// cannot tell it from a real bug.
//
// With the limits below, going one step past any of them throws an ordinary
// `GrammarDepthExceededError` (a `GrammarParseError`) instead, long before
// the stack runs out.
//
// Three limits, one error
// -----------------------
//
//   rule depth    How many grammar rules are open at once. This is the knob
//                 callers turn (`GrammarParserOptions.maxDepth`).
//   frame depth   How many of the parser's own stack frames are open, counted
//                 from above. Rule depth alone does not bound the stack: in
//                 between two rules the parser holds a frame for every grammar
//                 element on the path (alternation, sequence, group, ...), and
//                 how many that is depends on how the grammar is written. This
//                 limit is a fixed constant (`maxFrameDepth`), measured
//                 against the VM's stack, and no option raises it.
//   tree height   How tall the returned tree is. A packrat memo hit replays a
//                 finished subtree without recursing, and a left-recursive
//                 rule grows its result one level per loop iteration without
//                 recursing either, so neither is caught by the two counters
//                 above. Every node therefore records its height, and a node
//                 whose level plus height would pass `maxDepth` is refused.
//                 A successful parse returns a tree at most `maxDepth` nodes
//                 tall (the root is level 1), so recursive consumers of the
//                 tree (`walkAST`, `findNodes`, `collectTokens`, a caller's
//                 own visitor) have a known height to plan for.
//
// The refusal is fatal and sticky
// -------------------------------
//
// A refusal is THROWN, never returned as an ordinary "no match". A no-match
// would be memoized and backtracked past like any other: an alternation would
// try its next choice, an optional would match nothing, a repetition would
// stop early, a negative lookahead would succeed. Input nested too deep for
// one reading could then steer the parse into a different, more lenient
// reading and come back as a success with the wrong tree (lesson
// "PEG depth caps must fail the whole parse, not just the alternative"). A
// throw unwinds the whole parse instead: no alternative runs, nothing more is
// memoized, and no growth loop sees a half-finished state.
//
// The parser also keeps the error. Its memo was abandoned mid-parse (rules
// that were open still hold their "in progress" seed entries), so a second
// `parse()` on the same parser throws the same error again instead of reading
// that memo.

/// The stable text of a depth-limit refusal. The full message is
///
///     input nests deeper than the supported limit (N)
///
/// where N is the rule-depth limit in force (`maxDepth`), whichever of the
/// three limits refused. The other ports of this parser use the same words,
/// so a cross-port test can match one string. Prefer matching the type
/// (`on GrammarDepthExceededError`) or `GrammarParseError.depthExceeded`.
const String depthExceededMessage =
    'input nests deeper than the supported limit';

/// The rule-depth limit used when `GrammarParserOptions.maxDepth` is null.
///
/// How the number was chosen
/// -------------------------
///
/// The simplest nesting grammar,
///
///     expr = LPAREN expr RPAREN | NUMBER ;
///
/// opens one rule per parenthesis. Before this limit existed (the parser as
/// it was on `main`, no `maxDepth`), it overflowed the Dart VM's default
/// stack at 1,282 open rules in a warmed-up process and at 1,457 in a fresh
/// one (Dart 3.12.2, linux_x64, JIT). A quarter of the lower number is 320;
/// the default is 256, the power of two below it and the same number the
/// reference port uses: five times below that overflow. The parser as it is
/// now overflows that grammar at 1,214 open rules at the earliest (fresh
/// process), still 4.7 times above 256.
///
/// Grammars that spend more stack per rule (a precedence ladder, or many
/// nested groups inside one rule) run out of frames before they run out of
/// rules. `maxFrameDepth` keeps those at four times headroom too.
///
/// What it allows
/// --------------
///
/// The limit counts rules, not source brackets. A grammar spends one or more
/// rules per level of source nesting: 256 rules is 255 nested parentheses in
/// the grammar above, about 127 nested arrays in a grammar that spends two
/// rules per bracket (`value -> array -> value`), and fewer in a deep
/// precedence ladder. It is also the tallest tree a parse may return, which
/// matters for left recursion: `sum = sum PLUS NUMBER | NUMBER` builds one
/// level per `+`, so a chain of about 256 terms is refused. Hand-written code
/// and data essentially never nest more than a few dozen levels.
const int defaultMaxDepth = 256;

/// The largest `GrammarParserOptions.maxDepth` a caller may ask for.
///
/// Raising the rule-depth limit is allowed, for trusted input that nests
/// deeper than the default admits, but the limit cannot be turned off: a
/// value above this ceiling is refused with a `RangeError` rather than
/// clamped or read as "unlimited", so a caller who passes a huge number
/// believing it disables the check finds out at once.
///
/// Raising `maxDepth` never raises `maxFrameDepth`, so the parser's stack
/// stays protected whatever is asked for. What the ceiling bounds is the
/// height of the returned tree, which recursive code must then walk:
/// `walkAST`, `findNodes`, `collectTokens` and `ASTNode.hashCode` are all
/// recursive. On a left-recursive chain they overflowed the default stack at
/// a tree height of 6,316 at the earliest (`hashCode`, fresh process;
/// `findNodes` at 6,315 warm), so 1,024 leaves six times headroom.
const int maxDepthCeiling = 1024;

/// The most stack the parser may hold at once, counted in frame units.
///
/// What is counted
/// ---------------
///
/// Every recursive path through the parser passes through `_matchElement`: a
/// rule is entered only from a rule-reference element, and every element kind
/// that nests (sequence, alternation, group, optional, the repetitions,
/// lookahead) calls `_matchElement` again for what it contains. So the
/// parser counts its own frames from above, as they are opened:
///
///     group, optional               1   `_matchElement` alone
///     other elements                2   `_matchElement` plus the per-kind
///                                       method it calls (`_matchSequence`,
///                                       `_matchAlternation`, ...)
///     separated repetition          3   the per-kind method with most state
///     open rule (ruleFrameCost)     2   `_parseRule` and `_parseRuleBody`
///
/// The unit is the stack one group frame takes. The weights are measured,
/// not guessed: with them, the overflow of every grammar shape below lands
/// within a few percent of the same count (separated repetitions, lookaheads
/// and left recursion land higher, so they are charged a little more than
/// they cost). Everything else the parser calls (token matching, tracing,
/// building a node) returns before the next element is tried, so it adds a
/// fixed amount on top, not an amount the input chooses.
///
/// How the number was chosen
/// -------------------------
///
/// With every limit removed, the count at the overflow of the VM's default
/// stack was, in a fresh process (Dart 3.12.2, linux_x64, JIT; a fresh
/// process runs unoptimized code, whose frames are the largest):
///
///     grammar shape (one rule level per "(")           units at overflow
///     -----------------------------------------------  -----------------
///     200 nested sequences  `( e [ COMMA ] )` in a rule       9,480
///     200 nested groups or optionals                          9,484
///     200 nested repetitions `{ e COMMA }`                    9,680
///     200 nested alternations `( e | COMMA )`                 9,747
///     200 nested one-or-more repetitions                      9,886
///     `expr = LPAREN expr RPAREN | NUMBER`                    9,706
///     50 rules chained `a = b ; b = c ; ...`                  9,678
///     five in-repo language grammars, nested brackets         9,636 to 9,677
///     200 nested lookaheads                                  10,326
///     left recursion `expr = expr PLUS term | term`, 1+(1+(  11,598
///     200 nested separated repetitions                       12,143
///
/// A warmed-up process (optimized code) and an AOT `dart compile exe` binary
/// both went deeper (about 1.2 and 2 times), and a spawned isolate matched
/// the main isolate. The lowest is 9,480; a quarter of it is 2,370, and the
/// limit is 2,048, 4.6 times below the earliest overflow seen. That headroom
/// also covers whatever stack the caller was already using when it called
/// `parse()`. `test/grammar_parser_headroom_test.dart` measures it again on
/// every run, in fresh processes with the limits lifted, and fails if any of
/// the shapes above overflows before four times the limit.
///
/// With these weights the paren grammar above spends 8 units per rule, so it
/// reaches exactly 256 rules; the real grammars measured spend 6.3 to 7.5, so
/// they reach 256 rules too. A grammar that spends more stops at the frame
/// limit first.
///
/// Frames are bigger on other CPU architectures (the reference port measured
/// about 15% less depth on arm64 than on x64); the headroom test is what
/// catches a platform where four times no longer holds.
const int maxFrameDepth = 2048;

/// What an open rule costs against [maxFrameDepth], in frame units.
///
/// A rule keeps two frames on the stack while its body is matched
/// (`_parseRule` and `_parseRuleBody`). Measured against nested groups and
/// against a chain of rules that only refer to the next one, the two cost
/// 1.9 to 2.0 units together, so a rule is charged 2.
const int ruleFrameCost = 2;

/// What matching [element] costs against [maxFrameDepth], in frame units (see
/// the table there). Tokens and literals never nest, so their cost only
/// matters at the deepest point, where charging them errs on the safe side.
int _elementFrameCost(GrammarElement element) {
  if (element is Group || element is Optional) {
    return 1;
  }
  if (element is SeparatedRepetition) {
    // Measured at 2.4 units: rounded up, never down.
    return 3;
  }
  return 2;
}

/// Which of the three depth limits refused (see `GrammarDepthExceededError`).
enum GrammarDepthLimit {
  /// More than `maxDepth` rules were open at once.
  ruleDepth,

  /// More than `maxFrameDepth` parser frames were open at once.
  frameDepth,

  /// A memoized or left-recursively grown subtree would have made the tree
  /// taller than `maxDepth`.
  treeHeight,
}

class GrammarParserOptions {
  const GrammarParserOptions(
      {this.trace = false, this.traceWriter, this.maxDepth});

  final bool trace;
  final void Function(String message)? traceWriter;

  /// The rule-depth limit: the most grammar rules that may be open at once,
  /// and the tallest tree a parse may return.
  ///
  /// `null` (the default) means [defaultMaxDepth]. Any other value must be a
  /// whole number from 1 to [maxDepthCeiling]: lower it for a tighter budget,
  /// raise it for trusted input that nests deeper. There is no value that
  /// turns the limit off. (Before the limit was on by default, `null` meant
  /// "no limit"; it now means the default.)
  ///
  /// Whatever this says, the parser also refuses once it holds
  /// [maxFrameDepth] frames, which is what keeps the stack safe.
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

  /// True when the parse was refused because the input nests deeper than a
  /// depth limit, rather than because it does not match the grammar. The
  /// error is then a [GrammarDepthExceededError]. Callers that sort errors
  /// into "syntax" and "resource limit" can match on this (or on the type),
  /// not on the message.
  bool get depthExceeded => false;

  @override
  String toString() {
    if (token == null) {
      return 'Parse error: $message';
    }
    return 'Parse error at ${token!.line}:${token!.column}: $message';
  }
}

/// The parse was refused because the input nests deeper than a depth limit.
///
/// It is fatal: no alternative, optional, repetition, lookahead or memo entry
/// is tried after it, so the parse never succeeds with a different reading of
/// the input. It is also sticky: calling `parse()` again on the same parser
/// throws it again.
class GrammarDepthExceededError extends GrammarParseError {
  GrammarDepthExceededError(this.maxDepth, this.limit, [Token? token])
      : super('$depthExceededMessage ($maxDepth)', token);

  /// The rule-depth limit in force (the `N` in the message).
  final int maxDepth;

  /// Which limit refused: the rule depth, the frame depth or the tree height.
  final GrammarDepthLimit limit;

  @override
  bool get depthExceeded => true;
}

/// Validate `GrammarParserOptions.maxDepth`: null means the default;
/// otherwise a whole number from 1 to [maxDepthCeiling]. Out-of-range values
/// are refused, not clamped, so a caller who meant "unlimited" finds out at
/// once instead of at the first deep input.
int _checkMaxDepth(int? requested) {
  if (requested == null) {
    return defaultMaxDepth;
  }
  if (requested < 1 || requested > maxDepthCeiling) {
    throw RangeError.range(
      requested,
      1,
      maxDepthCeiling,
      'maxDepth',
      'the rule-depth limit cannot be turned off; use a value from 1 to '
          '$maxDepthCeiling, or null for the default ($defaultMaxDepth)',
    );
  }
  return requested;
}

class _MemoEntry {
  const _MemoEntry({
    required this.children,
    required this.endPos,
    required this.ok,
  });

  final List<Object>? children;
  final int endPos;
  final bool ok;
}

class GrammarParser {
  GrammarParser(
    List<Token> tokens,
    this.grammar, {
    GrammarParserOptions? options,
  })  : _tokens = List<Token>.from(tokens),
        _trace = options?.trace ?? false,
        _traceWriter = options?.traceWriter,
        _maxDepth = _checkMaxDepth(options?.maxDepth) {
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
  final bool _trace;
  final void Function(String message)? _traceWriter;
  final List<GrammarPreParseHook> _preParseHooks = <GrammarPreParseHook>[];
  final List<GrammarPostParseHook> _postParseHooks = <GrammarPostParseHook>[];

  late final bool _newlinesSignificant;
  int _position = 0;
  int _furthestPos = 0;
  final List<String> _furthestExpected = <String>[];

  /// The rule-depth limit in force (see [defaultMaxDepth]).
  final int _maxDepth;

  /// How many rules are open right now: the parser's own recursion depth.
  int _depth = 0;

  /// How many parser frames are open right now, counted from above in
  /// element frames (see [maxFrameDepth]).
  int _frames = 0;

  /// The height, in nodes, of each node this parser built. Keyed by identity
  /// (an `Expando` never calls `ASTNode.==` or `hashCode`, which are
  /// recursive), and weak, so it does not keep discarded trees alive.
  final Expando<int> _heights = Expando<int>('ASTNode height');

  /// The depth-limit error, once thrown (see the DEPTH LIMITS notes above).
  GrammarDepthExceededError? _depthError;

  bool get newlinesSignificant => _newlinesSignificant;

  /// The rule-depth limit this parser enforces: `options.maxDepth`, or
  /// [defaultMaxDepth] when that was null.
  int get maxDepth => _maxDepth;

  void addPreParse(GrammarPreParseHook hook) {
    _preParseHooks.add(hook);
  }

  void addPostParse(GrammarPostParseHook hook) {
    _postParseHooks.add(hook);
  }

  ASTNode parse() {
    // Sticky: once refused, always refused (see the DEPTH LIMITS notes).
    final refused = _depthError;
    if (refused != null) {
      throw refused;
    }
    // Both counters start from zero, whatever an earlier call left behind.
    _depth = 0;
    _frames = 0;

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
    // A depth refusal anywhere below throws straight out of this call; it
    // never comes back as a null result.
    final result = _parseRule(entryRule.name);
    if (result == null) {
      final token = _current();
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

  /// Throw the fatal depth-limit error and keep it, so a later `parse()` on
  /// this parser throws it again. Every limit refuses through here.
  Never _refuseDepth(GrammarDepthLimit limit) {
    final error = GrammarDepthExceededError(_maxDepth, limit, _current());
    _depthError = error;
    throw error;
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

  /// Enter a rule: the rule-depth and frame-depth checks, then the rule.
  ///
  /// The checks come before the memo lookup, so a memoized hit counts too:
  /// a hit costs no stack, but refusing it keeps the counting simple and
  /// errs on the safe side.
  ASTNode? _parseRule(String ruleName) {
    if (_depth >= _maxDepth) {
      _refuseDepth(GrammarDepthLimit.ruleDepth);
    }
    if (_frames + ruleFrameCost > maxFrameDepth) {
      _refuseDepth(GrammarDepthLimit.frameDepth);
    }
    _depth++;
    _frames += ruleFrameCost;
    // No try/finally: the only thing that can unwind through here is a
    // depth refusal (or an error the VM raises), after which this parser is
    // finished, and `parse()` resets both counters before it starts anyway.
    final node = _parseRuleBody(ruleName);
    _frames -= ruleFrameCost;
    _depth--;
    return node;
  }

  ASTNode? _parseRuleBody(String ruleName) {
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
        // A replay puts the whole memoized subtree below the current level,
        // which may be deeper than where it was built: `_createNode` checks
        // the tree height again.
        return _createNode(ruleName, cached.children!);
      }
    }

    final startPos = _position;
    if (idx != null) {
      final key = '$idx,$startPos';
      _memo[key] = _MemoEntry(children: null, endPos: startPos, ok: false);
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

      // Left recursion (Warth et al., "Packrat Parsers Can Support Left
      // Recursion", 2008): seed the memo with the match so far and re-match
      // the body, which now finds that seed when it refers to this rule at
      // this position, and so grows the match by one level. Each iteration
      // wraps the previous result in one more node without recursing, so
      // the tree-height check in `_createNode` (run when the body replays
      // the seed) is what bounds the growth.
      if (children != null) {
        while (true) {
          final previousEnd = _position;
          _position = startPos;
          _memo[key] = _MemoEntry(
            children: List<Object>.unmodifiable(children!),
            endPos: previousEnd,
            ok: true,
          );
          final newChildren = _matchElement(rule.body);
          if (newChildren == null || _position <= previousEnd) {
            _position = previousEnd;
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
      _position = startPos;
      _recordFailure(ruleName);
      return null;
    }

    return _createNode(ruleName, children);
  }

  /// Build the node for [ruleName] at the current rule level (`_depth`, the
  /// root being level 1), refusing it if the tree would be taller than
  /// `maxDepth`.
  ///
  /// A node's height is one more than its tallest child's. A node built by
  /// ordinary descent can never fail the check, because the rule-depth check
  /// already stopped the descent at `maxDepth` levels; only a memo replay or
  /// a left-recursive growth step, which add height without descending, can.
  ASTNode _createNode(String ruleName, List<Object> children) {
    var height = 1;
    int? startLine;
    int? startColumn;
    int? endLine;
    int? endColumn;
    for (final child in children) {
      if (child is ASTNode) {
        final childHeight = (_heights[child] ?? 1) + 1;
        if (childHeight > height) {
          height = childHeight;
        }
        // A child built by this parser already carries the position of its
        // first and last token (null when it has none), so the span is read
        // from the children rather than by walking down the tree.
        if (child.startLine != null) {
          startLine ??= child.startLine;
          startColumn ??= child.startColumn;
          endLine = child.endLine;
          endColumn = child.endColumn;
        }
      } else if (child is Token) {
        startLine ??= child.line;
        startColumn ??= child.column;
        endLine = child.line;
        endColumn = child.column;
      }
    }
    if (_depth - 1 + height > _maxDepth) {
      _refuseDepth(GrammarDepthLimit.treeHeight);
    }
    final node = ASTNode(
      ruleName: ruleName,
      children: children,
      startLine: startLine,
      startColumn: startColumn,
      endLine: endLine,
      endColumn: endColumn,
    );
    _heights[node] = height;
    return node;
  }

  // ---------------------------------------------------------------------------
  // Element matching
  //
  // `_matchElement` is a small dispatcher that does the frame-depth check and
  // then calls one small method per element kind. Nested input recurses
  // through these methods, and a frame costs its full size whether or not
  // its locals are in use, so keeping each method small keeps each level of
  // nesting cheap.
  // ---------------------------------------------------------------------------

  List<Object>? _matchElement(GrammarElement element) {
    final cost = _elementFrameCost(element);
    if (_frames + cost > maxFrameDepth) {
      _refuseDepth(GrammarDepthLimit.frameDepth);
    }
    _frames += cost;
    final List<Object>? result;
    if (element is Sequence) {
      result = _matchSequence(element.elements);
    } else if (element is Alternation) {
      result = _matchAlternation(element.choices);
    } else if (element is Repetition) {
      result = _matchRepeated(element.element, <Object>[]);
    } else if (element is Optional) {
      // Zero or one: a failed match is an empty success.
      result = _matchElement(element.element) ?? <Object>[];
    } else if (element is Group) {
      result = _matchElement(element.element);
    } else if (element is RuleReference) {
      result = element.isToken
          ? _matchTokenReference(element.name)
          : _matchRuleReference(element.name);
    } else if (element is Literal) {
      result = _matchLiteral(element.value);
    } else if (element is PositiveLookahead) {
      result = _matchLookahead(element.element) ? <Object>[] : null;
    } else if (element is NegativeLookahead) {
      result = _matchLookahead(element.element) ? null : <Object>[];
    } else if (element is OneOrMoreRepetition) {
      result = _matchOneOrMore(element.element);
    } else if (element is SeparatedRepetition) {
      result = _matchSeparated(element);
    } else {
      result = null;
    }
    _frames -= cost;
    return result;
  }

  /// `A B C`: match each in turn; all must succeed.
  List<Object>? _matchSequence(List<GrammarElement> elements) {
    final savedPosition = _position;
    final children = <Object>[];
    for (var i = 0; i < elements.length; i++) {
      final result = _matchElement(elements[i]);
      if (result == null) {
        _position = savedPosition;
        return null;
      }
      children.addAll(result);
    }
    return children;
  }

  /// `A | B | C`: try each from the same position; the first match wins.
  List<Object>? _matchAlternation(List<GrammarElement> choices) {
    final savedPosition = _position;
    for (var i = 0; i < choices.length; i++) {
      _position = savedPosition;
      final result = _matchElement(choices[i]);
      if (result != null) {
        return result;
      }
    }
    _position = savedPosition;
    return null;
  }

  /// `{ A }`: match [element] as many times as it matches, appending each
  /// match to [children].
  List<Object> _matchRepeated(GrammarElement element, List<Object> children) {
    while (true) {
      final repetitionPosition = _position;
      final result = _matchElement(element);
      if (result == null) {
        _position = repetitionPosition;
        return children;
      }
      children.addAll(result);
    }
  }

  /// `{ A }+`: one required match, then as many more as match.
  List<Object>? _matchOneOrMore(GrammarElement element) {
    final savedPosition = _position;
    final first = _matchElement(element);
    if (first == null) {
      _position = savedPosition;
      return null;
    }
    return _matchRepeated(element, <Object>[...first]);
  }

  /// `{ A // SEP }` and `{ A // SEP }+`: `A { SEP A }`, at least one `A`
  /// when `atLeastOne`.
  List<Object>? _matchSeparated(SeparatedRepetition element) {
    final savedPosition = _position;
    final first = _matchElement(element.element);
    if (first == null) {
      _position = savedPosition;
      return element.atLeastOne ? null : <Object>[];
    }
    final children = <Object>[...first];
    while (true) {
      final separatorPosition = _position;
      final separator = _matchElement(element.separator);
      if (separator == null) {
        _position = separatorPosition;
        break;
      }
      final next = _matchElement(element.element);
      if (next == null) {
        _position = separatorPosition;
        break;
      }
      children
        ..addAll(separator)
        ..addAll(next);
    }
    return children;
  }

  /// `&A` and `!A`: whether [element] matches here. Consumes nothing.
  bool _matchLookahead(GrammarElement element) {
    final savedPosition = _position;
    final result = _matchElement(element);
    _position = savedPosition;
    return result != null;
  }

  /// A reference to another grammar rule.
  List<Object>? _matchRuleReference(String name) {
    final savedPosition = _position;
    final node = _parseRule(name);
    if (node == null) {
      _position = savedPosition;
      return null;
    }
    return <Object>[node];
  }

  /// A quoted literal, matched against the token's text.
  List<Object>? _matchLiteral(String value) {
    var token = _current();
    if (!_newlinesSignificant) {
      while (token.type == 'NEWLINE') {
        _position += 1;
        token = _current();
      }
    }
    if (token.value == value) {
      _position += 1;
      return <Object>[token];
    }
    _recordFailure(_quoted(value));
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
