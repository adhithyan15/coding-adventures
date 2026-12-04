/// Stateful Ruby lexer.
library;

import 'dart:collection';
import 'dart:convert';

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_state_machine/state_machine.dart';

import 'lex_state.dart';
import 'machine.dart';
import 'oracle.dart';

/// The most source bytes one lexer accepts: 1 MiB.
const int maxSourceBytes = 1024 * 1024;

/// Engine steps the trace may hold before the lexer drops it. Always
/// this in production; tests lower/raise it via [RubyLexer.engineTraceLimit].
const int _defaultEngineTraceLimit = 4096;

/// Synthetic type name for budget-refusal tokens.
const String budgetRefusalTypeName = 'RUBY_LEX_BUDGET_EXCEEDED';

/// Why lexing stopped, for the entry points that return failures.
sealed class RubyLexError implements Exception {
  const RubyLexError();

  /// A budget was exceeded; nothing of the offending input was lexed.
  const factory RubyLexError.budget({
    required String which,
    required int limit,
    required int actual,
  }) = RubyLexBudget;

  /// Every other failure: an unknown era, or a state-machine error.
  const factory RubyLexError.lex(String message) = RubyLexFailure;

  @override
  String toString() => switch (this) {
        RubyLexBudget(which: final w, limit: final l, actual: final a) =>
          'ruby lexer: $w ($a) exceed the limit of $l',
        RubyLexFailure(message: final m) => m,
      };
}

/// A budget was exceeded.
final class RubyLexBudget extends RubyLexError {
  const RubyLexBudget(
      {required this.which, required this.limit, required this.actual});

  /// Budget name (`"source bytes"`).
  final String which;

  /// Budget value.
  final int limit;

  /// What the input would have brought the total to.
  final int actual;

  @override
  bool operator ==(Object other) =>
      other is RubyLexBudget &&
      other.which == which &&
      other.limit == limit &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash('budget', which, limit, actual);
}

/// Every other failure: an unknown era, or a state-machine error.
final class RubyLexFailure extends RubyLexError {
  const RubyLexFailure(this.message);

  /// The failure message.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is RubyLexFailure && other.message == message;

  @override
  int get hashCode => Object.hash('lex', message);
}

/// Non-fatal diagnostic produced by the lexer.
class Diagnostic {
  const Diagnostic(
      {required this.code, required this.line, required this.column});

  /// Machine-readable code.
  final String code;

  /// 1-based line.
  final int line;

  /// 1-based column.
  final int column;

  @override
  bool operator ==(Object other) {
    return other is Diagnostic &&
        other.code == code &&
        other.line == line &&
        other.column == column;
  }

  @override
  int get hashCode => Object.hash(code, line, column);

  @override
  String toString() => 'Diagnostic($code at $line:$column)';
}

/// A heredoc opener whose body is still owed.
class _PendingHeredoc {
  _PendingHeredoc({
    required this.tag,
    required this.opIdx,
    required this.tagIdx,
    required this.variant,
  });

  /// The tag name. The body ends at the first tag-only line.
  final String tag;

  /// Index of the `<<` Op token, replaced by the assembled String.
  final int opIdx;

  /// Index of the tag `Name` token, removed on finalize.
  final int tagIdx;

  /// Accumulated body text including embedded newlines.
  final StringBuffer body = StringBuffer();

  /// Opener variant, captured at open time.
  final HeredocVariant variant;
}

/// Heredoc opener form.
enum HeredocVariant {
  /// `<<EOF` — terminator at column 0, body verbatim.
  plain,

  /// `<<-EOF` — indent-tolerant terminator, body verbatim.
  dashIndent,

  /// `<<~EOF` — indent-tolerant terminator, body dedented.
  tildeIndent,
}

/// Stateful Ruby lexer.
class RubyLexer {
  RubyLexer._({
    required EffectfulStateMachine machine,
    required ParserOracle oracle,
    required String era,
    required int engineTraceLimit,
  })  : _machine = machine,
        _oracle = oracle,
        _era = era,
        _engineTraceLimit = engineTraceLimit;

  /// Build a fresh lexer for the given Ruby version with the default
  /// [NoLocals] oracle. Throws a [String] message on failure, mirroring
  /// the reference's `Result<Self, String>` channel.
  factory RubyLexer(String version) {
    return RubyLexer.withOracle(version, const NoLocals());
  }

  /// Build a fresh lexer with an explicit parser-feedback oracle.
  factory RubyLexer.withOracle(String version, ParserOracle oracle) {
    final definition = definitionForVersion(version);
    final EffectfulStateMachine machine;
    try {
      machine = EffectfulStateMachine.fromDefinition(definition);
      // coverage:ignore-start
      // PROOF: unreachable — the embedded TOML parses for all 15 eras
      // (pinned by the machine tests) and always yields a non-empty
      // transducer definition, the only shapes fromDefinition rejects.
    } on StateMachineDefinitionError catch (e) {
      throw 'failed to build ruby lexer state machine: ${e.message}';
      // coverage:ignore-end
    }
    final canonicalEra = version.isEmpty ? '1.8' : version;
    return RubyLexer._(
      machine: machine,
      oracle: oracle,
      era: canonicalEra,
      engineTraceLimit: _defaultEngineTraceLimit,
    );
  }

  final EffectfulStateMachine _machine;
  final List<Token> _tokens = [];
  final List<Diagnostic> _diagnostics = [];
  final StringBuffer _textBuffer = StringBuffer();
  int _line = 1;
  int _column = 1;
  int _tokenStartLine = 1;
  int _tokenStartColumn = 1;
  LexState _lexState = LexState.exprBeg;
  String _lastName = '';
  final ParserOracle _oracle;
  int _interpBraceDepth = 0;
  final ListQueue<_PendingHeredoc> _pendingHeredocs =
      ListQueue<_PendingHeredoc>();
  int? _heredocOpCandidate;
  final List<int> _retiredHeredocTags = [];
  final String _era;
  final List<bool> _whitespaceBeforeToken = [];
  bool _whitespacePending = false;
  bool _suppressRegexOpen = false;
  int _bytesPushed = 0;
  int _engineTraceLimit;

  /// Test-only: finalize heredocs with the pre-#18814 body so the
  /// differential tests can compare the two.
  bool referenceHeredocs = false;

  /// Current lex-state, exposed for tests and tooling.
  LexState get lexState => _lexState;

  /// Emitted tokens. Mutable test-support surface mirroring in-crate
  /// test access in the reference.
  List<Token> get tokens => _tokens;
  set tokens(List<Token> value) {
    _tokens
      ..clear()
      ..addAll(value);
  }

  /// Emitted diagnostics.
  List<Diagnostic> get diagnostics =>
      List<Diagnostic>.unmodifiable(_diagnostics);

  /// Per-token whitespace flags. Mutable test-support surface.
  List<bool> get whitespaceBeforeToken => _whitespaceBeforeToken;
  set whitespaceBeforeToken(List<bool> value) {
    _whitespaceBeforeToken
      ..clear()
      ..addAll(value);
  }

  /// Engine trace budget. Mutable test-support surface.
  int get engineTraceLimit => _engineTraceLimit;
  set engineTraceLimit(int value) {
    _engineTraceLimit = value;
  }

  /// The Ruby era this lexer targets. Test-support surface: the
  /// differential reference pipeline reads it for era gating.
  String get era => _era;

  /// Feed the whole source into the lexer.
  ///
  /// Characters normally flow through the engine one at a time via
  /// [_stepChar], but when a line-ending newline is fed and one or
  /// more `<<TAG` openers are pending, the next lines divert straight
  /// into each pending heredoc body until every terminator is seen.
  ///
  /// Refuses, before reading a byte, any source that would take the
  /// total pushed past [maxSourceBytes], throwing [RubyLexBudget]. A
  /// refused call changes nothing.
  void push(String source) {
    final total = _bytesPushed + utf8.encode(source).length;
    if (total > maxSourceBytes) {
      throw RubyLexBudget(
          which: 'source bytes', limit: maxSourceBytes, actual: total);
    }
    _bytesPushed = total;
    final chars = source.runes.toList();
    var i = 0;
    while (i < chars.length) {
      // `__END__` alone on a line (column 0) terminates the program:
      // everything after it is the DATA section, not Ruby code. The
      // line-start guard means we only trigger during normal lexing.
      if ((i == 0 || chars[i - 1] == 0x0A) && _isEndMarker(chars, i)) {
        break;
      }
      final ch = chars[i];
      // `/=` compound-assignment guard: a `/` immediately followed by
      // `=` is emitted as a plain Op so the compound-assign fusion
      // pass can fold `Op(/) Equals` into `Name("/=")`.
      _suppressRegexOpen =
          ch == 0x2F && i + 1 < chars.length && chars[i + 1] == 0x3D;
      // PROOF for the three catches below: unreachable — the error
      // channel exists for engine failures, but the fixed TOML machine
      // is total: 200k+ differential inputs across 7 eras plus corpora
      // and soups produced zero engine refusals, and every state
      // carries broad (`anything`) transitions as catch-alls.
      try {
        _stepChar(ch);
        // coverage:ignore-start
      } on String catch (s) {
        throw RubyLexFailure(s);
        // coverage:ignore-end
      }
      _suppressRegexOpen = false;
      try {
        _forgetEngineTrace();
        // coverage:ignore-start
      } on String catch (s) {
        throw RubyLexFailure(s);
        // coverage:ignore-end
      }
      i += 1;
      if (ch == 0x0A && _pendingHeredocs.isNotEmpty) {
        try {
          i = _captureHeredocBodies(chars, i);
          // coverage:ignore-start
        } on String catch (s) {
          throw RubyLexFailure(s);
          // coverage:ignore-end
        }
      }
    }
  }

  /// Keep the engine's step trace from growing with the input.
  ///
  /// The engine appends a copy of every step it takes to a trace that
  /// only [EffectfulStateMachine.reset] clears. Every
  /// [_engineTraceLimit] steps the trace is dropped: `reset` clears
  /// it (and rewinds the engine to its initial state), and
  /// [EffectfulStateMachine.setCurrentState] puts the engine straight
  /// back where it was.
  void _forgetEngineTrace() {
    if (_machine.trace.length < _engineTraceLimit) {
      return;
    }
    final current = _machine.currentState;
    _machine.reset();
    try {
      _machine.setCurrentState(current);
      // coverage:ignore-start
      // PROOF: unreachable — `current` was just read from this
      // machine, so it is always a declared state.
    } on StateMachineDefinitionError catch (e) {
      throw 'ruby lexer: failed to restore the engine state after '
          'dropping its trace: ${e.message}';
      // coverage:ignore-end
    }
  }

  /// True iff `chars[i..]` is exactly the program-terminator line
  /// `__END__` (assumed to start at column 0 by the caller), followed
  /// by end-of-input, newline, or carriage return.
  static bool _isEndMarker(List<int> chars, int i) {
    const mark = [0x5F, 0x5F, 0x45, 0x4E, 0x44, 0x5F, 0x5F];
    if (i + mark.length > chars.length) {
      return false;
    }
    for (var k = 0; k < mark.length; k++) {
      if (chars[i + k] != mark[k]) {
        return false;
      }
    }
    if (i + mark.length >= chars.length) {
      return true;
    }
    final c = chars[i + mark.length];
    return c == 0x0A || c == 0x0D;
  }

  /// Body slurp. Called after the newline that ends the opener line.
  /// Reads whole lines from `chars[i..]`, appending each to the front
  /// pending heredoc's body until a line equal to its tag arrives.
  /// Returns the new cursor position.
  int _captureHeredocBodies(List<int> chars, int i) {
    final finalized = <_PendingHeredoc>[];
    while (_pendingHeredocs.isNotEmpty) {
      if (i >= chars.length) {
        // Unterminated heredoc — record a diagnostic, then finalize
        // each pending entry with whatever body we collected.
        _diagnostics.add(Diagnostic(
            code: 'unterminated-heredoc', line: _line, column: _column));
        while (_pendingHeredocs.isNotEmpty) {
          finalized.add(_pendingHeredocs.removeFirst());
        }
        break;
      }
      // Read one line (up to and including `\n`, or to EOF).
      final lineStart = i;
      while (i < chars.length && chars[i] != 0x0A) {
        i += 1;
      }
      final line = String.fromCharCodes(chars, lineStart, i);
      final hadNewline = i < chars.length && chars[i] == 0x0A;
      if (hadNewline) {
        i += 1;
        _line += 1;
        _column = 1;
      }
      // Terminator match depends on the opener variant: exact line ==
      // tag for plain, leading-whitespace-tolerant for dash/tilde.
      final front = _pendingHeredocs.first;
      final isTerminator = switch (front.variant) {
        HeredocVariant.plain => line == front.tag,
        HeredocVariant.dashIndent ||
        HeredocVariant.tildeIndent =>
          _trimStartRust(line) == front.tag,
      };
      if (isTerminator) {
        finalized.add(_pendingHeredocs.removeFirst());
      } else {
        front.body.write(line);
        if (hadNewline) {
          front.body.write('\n');
        }
      }
    }
    // Apply token replacements in descending op order.
    finalized.sort((a, b) => b.opIdx.compareTo(a.opIdx));
    for (final h in finalized) {
      if (referenceHeredocs) {
        _refFinalizeHeredoc(h);
        continue;
      }
      _finalizeHeredoc(h);
    }
    return i;
  }

  /// Splice a captured heredoc into the token stream. The `<<` Op
  /// token at `h.opIdx` becomes a [TokenType.string] token carrying
  /// the reconstructed heredoc source; the tag name is retired for
  /// later removal in one sweep.
  void _finalizeHeredoc(_PendingHeredoc h) {
    final rawBody = h.body.toString();
    final body = switch (h.variant) {
      HeredocVariant.plain || HeredocVariant.dashIndent => rawBody,
      HeredocVariant.tildeIndent => _stripCommonLeadingWhitespace(rawBody),
    };
    final prefix = switch (h.variant) {
      HeredocVariant.plain => '<<',
      HeredocVariant.dashIndent => '<<-',
      HeredocVariant.tildeIndent => '<<~',
    };
    final value = '$prefix${h.tag}\n$body${h.tag}';
    if (h.tagIdx < _tokens.length) {
      _retiredHeredocTags.add(h.tagIdx);
    }
    if (h.opIdx < _tokens.length) {
      final line = _tokens[h.opIdx].line;
      final column = _tokens[h.opIdx].column;
      _tokens[h.opIdx] = Token(
          type: TokenType.string, value: value, line: line, column: column);
    }
  }

  /// Signal end-of-input. Drains pending engine state, removes retired
  /// heredoc tags, then applies era-specific token-stream fusions.
  void finish() {
    drainMachine();
    _removeRetiredHeredocTags();
    _applyEraTokenFusions();
  }

  /// Remove every heredoc tag name that [_finalizeHeredoc] retired, in
  /// one sweep. Each tag's whitespace flag goes with it.
  void _removeRetiredHeredocTags() {
    if (_retiredHeredocTags.isEmpty) {
      return;
    }
    final retired = List<int>.of(_retiredHeredocTags)..sort();
    _retiredHeredocTags.clear();
    // dedup (sorted order kept)
    var w = 0;
    for (var r = 0; r < retired.length; r++) {
      if (w == 0 || retired[r] != retired[w - 1]) {
        retired[w] = retired[r];
        w++;
      }
    }
    retired.length = w;
    _removeSortedIndices(_tokens, retired);
    _removeSortedIndices(_whitespaceBeforeToken, retired);
  }

  /// Feed end-of-input to the engine until it reaches its final state.
  /// Test-support surface: the differential tests call it on its own
  /// to capture the stream before any fusion pass.
  void drainMachine() {
    const maxDrain = 32;
    for (var k = 0; k < maxDrain; k++) {
      if (_machine.isFinal()) {
        return;
      }
      final EffectfulStep step;
      try {
        step = _machine.process(const EffectfulInput.end());
        // coverage:ignore-start
        // PROOF: unreachable — the fixed TOML drains every reachable
        // state (every unterminated literal flushes through $end
        // transitions; the differential suites never refused an input).
      } on StateMachineDefinitionError catch (e) {
        throw 'ruby lexer drain error: ${e.message}';
        // coverage:ignore-end
      }
      _applyEffects(step.effects, null);
    }
    // coverage:ignore-start
    // PROOF: unreachable — the fixed TOML always reaches its final
    // state within a few $end steps (see above); the bound guards
    // against a looping TOML, which this one is not.
    throw 'ruby lexer did not reach final state within $maxDrain '
        'drain iterations';
    // coverage:ignore-end
  }

  /// Take the emitted tokens, removing retired heredoc tags first.
  List<Token> drainTokens() {
    _removeRetiredHeredocTags();
    final out = List<Token>.of(_tokens);
    _tokens.clear();
    return out;
  }

  /// Apply era-gated token-stream rewrites.
  void _applyEraTokenFusions() {
    runEraTokenFusions((_, __) {});
  }

  /// [_applyEraTokenFusions], calling [afterEach] with each step's
  /// name after the step runs. Test-support surface: production passes
  /// a no-op; the differential tests compare every step against the
  /// pre-#18814 reference pipeline.
  void runEraTokenFusions(void Function(String, RubyLexer) afterEach) {
    // Range fusions (`..` / `...`) are unconditional — first, so
    // later passes operate on the already-fused stream.
    _fuseRangeOps();
    afterEach('fuse_range_ops', this);
    // Radix-prefixed integers are pre-1.0 Ruby; no era gating.
    _fuseRadixIntegers();
    afterEach('fuse_radix_integers', this);
    // Float literals are pre-1.0 Ruby; runs after range fusion so
    // `1..5` doesn't get mistaken for a float.
    _fuseFloatLiterals();
    afterEach('fuse_float_literals', this);
    // Pre-fuse `>>` and `>>=` before compound-assign fusion.
    _fuseRightShifts();
    afterEach('fuse_right_shifts', this);
    // Compound-assignment operators; runs after float/radix fusions.
    _fuseCompoundAssigns();
    afterEach('fuse_compound_assigns', this);
    // Re-tag trailing-modifier keywords; runs last among the fusions.
    tagModifierKeywords();
    afterEach('tag_modifier_keywords', this);
    if (_eraAtLeast(_era, '1.9.1')) {
      _fuseLambdaArrow();
      afterEach('fuse_lambda_arrow', this);
    }
    if (_eraAtLeast(_era, '2.1')) {
      _fuseNumericSuffixes();
      afterEach('fuse_numeric_suffixes', this);
    }
    if (_eraAtLeast(_era, '2.3')) {
      _fuseSafeNav();
      afterEach('fuse_safe_nav', this);
    }
    if (_eraAtLeast(_era, '2.6')) {
      markEndlessRanges();
      afterEach('mark_endless_ranges', this);
    }
    if (_eraAtLeast(_era, '2.7')) {
      markNumberedBlockParams();
      afterEach('mark_numbered_block_params', this);
    }
    // Statement ends run last of all, after every fusion, so they see
    // the final token shapes.
    markStatementEnds();
    afterEach('mark_statement_ends', this);
  }

  /// Step the machine on one character. Honours `consume = false`
  /// transitions by re-feeding the same character (capped — a machine
  /// that ping-pongs without consuming input is a bug).
  void _stepChar(int ch) {
    // `/` disambiguation: before the state machine sees the slash,
    // manually divert it into the `regex_body` sub-machine when
    // context says regex.
    if (ch == 0x2F && _machine.currentState == 'data' && _shouldOpenRegex()) {
      try {
        _machine.setCurrentState('regex_body');
        // coverage:ignore-start
        // PROOF: unreachable — `regex_body` is a declared TOML state.
      } on StateMachineDefinitionError catch (e) {
        throw 'ruby lexer: failed to enter regex_body: ${e.message}';
        // coverage:ignore-end
      }
      _textBuffer.clear();
      _tokenStartLine = _line;
      _tokenStartColumn = _column;
      // The `/` is consumed but emits no token. Advance past it.
      _column += 1;
      return;
    }
    // `}` at brace-depth 0 inside `string_d_interp` closes the
    // `#{...}` interpolation.
    if (_machine.currentState == 'string_d_interp') {
      if (ch == 0x7B) {
        _interpBraceDepth += 1;
      } else if (ch == 0x7D) {
        if (_interpBraceDepth > 0) {
          _interpBraceDepth -= 1;
        } else {
          // Closing brace: append `}` to the string body and pop
          // back to string_d_body WITHOUT feeding `}` to the engine.
          _textBuffer.write('}');
          try {
            _machine.setCurrentState('string_d_body');
            // coverage:ignore-start
            // PROOF: unreachable — `string_d_body` is a declared TOML state.
          } on StateMachineDefinitionError catch (e) {
            throw 'ruby lexer: failed to leave string_d_interp: ${e.message}';
            // coverage:ignore-end
          }
          _column += 1;
          return;
        }
      }
    }
    final event = String.fromCharCode(ch);
    const maxReentry = 8;
    for (var k = 0; k < maxReentry; k++) {
      final EffectfulStep step;
      try {
        step = _machine.process(EffectfulInput.event(event));
        // coverage:ignore-start
        // PROOF: unreachable — fixed-TOML totality (see `push`).
      } on StateMachineDefinitionError catch (e) {
        throw 'ruby lexer error at $_line:$_column: ${e.message}';
        // coverage:ignore-end
      }
      _applyEffects(step.effects, ch);
      if (step.consume) {
        // Flag whitespace consumes so the next emitted token records
        // that whitespace preceded it.
        if (ch == 0x20 || ch == 0x09) {
          _whitespacePending = true;
        }
        if (ch == 0x0A) {
          _line += 1;
          _column = 1;
        } else {
          _column += 1;
        }
        return;
      }
    }
    // coverage:ignore-start
    // PROOF: unreachable — defensive by design: the fixed TOML has no
    // non-consuming cycle (8 re-entries never exhausted in 200k+
    // differential inputs).
    throw 'ruby lexer ping-pong at $_line:$_column — no transition '
        'consumed input';
    // coverage:ignore-end
  }

  /// Decide whether a `/` at the current position opens a regex
  /// literal, folding the lex-state and oracle answer together.
  bool _shouldOpenRegex() {
    if (_suppressRegexOpen) {
      return false;
    }
    if (_lexState.slashIsRegex) {
      return true;
    }
    if (_lexState.needsOracleForSlash) {
      return !_oracle.isLocal(_lastName);
    }
    return false;
  }

  /// Interpret one transition's effect strings.
  void _applyEffects(List<String> effects, int? current) {
    for (final raw in effects) {
      _applyOneEffect(raw, current);
    }
  }

  /// Interpret a single `verb` or `verb(arg)` effect string.
  void _applyOneEffect(String raw, int? current) {
    final (verb, arg) = _splitVerbArg(raw);
    switch (verb) {
      case 'clear_text':
        _textBuffer.clear();
        _tokenStartLine = _line;
        _tokenStartColumn = _column;
      case 'set_text':
        _textBuffer.clear();
        if (arg != null) {
          _textBuffer.write(arg);
        }
        _tokenStartLine = _line;
        _tokenStartColumn = _column;
      case 'append_text':
        if (arg == null) {
          throw 'append_text requires an argument';
        }
        if (arg == 'current') {
          if (current != null) {
            if (_textBuffer.isEmpty) {
              _tokenStartLine = _line;
              _tokenStartColumn = _column;
            }
            _textBuffer.writeCharCode(current);
          }
        } else {
          _textBuffer.write(_decodeActionLiteral(arg));
        }
      case 'emit':
        if (arg == null) {
          throw 'emit requires a token-kind argument';
        }
        _emitTokenByName(arg);
      case 'parse_error':
        _diagnostics.add(
            Diagnostic(code: arg ?? 'unknown', line: _line, column: _column));
      // coverage:ignore-start
      // PROOF: unreachable — the TOML action closure is exactly
      // {clear_text, set_text, append_text, emit, parse_error}
      // (enumerated mechanically from the embedded machine).
      default:
        throw 'ruby lexer: unknown action verb `$verb`';
      // coverage:ignore-end
    }
  }

  /// Emit one token of the named kind, plus heredoc-opener bookkeeping.
  void _emitTokenByName(String kindName) {
    // Snapshot the lex-state and the prior heredoc candidate before
    // [_pushToken] mutates state.
    final prevState = _lexState;
    final priorCandidate = _heredocOpCandidate;
    _heredocOpCandidate = null;
    switch (kindName) {
      case 'Eof':
        _pushToken(TokenType.eof, '');
      case 'Newline':
        _pushToken(TokenType.newline, '\n');
      case 'LParen':
        _pushToken(TokenType.lparen, '(');
      case 'RParen':
        _pushToken(TokenType.rparen, ')');
      case 'LBracket':
        _pushToken(TokenType.lbracket, '[');
      case 'RBracket':
        _pushToken(TokenType.rbracket, ']');
      case 'LBrace':
        _pushToken(TokenType.lbrace, '{');
      case 'RBrace':
        _pushToken(TokenType.rbrace, '}');
      case 'Comma':
        _pushToken(TokenType.comma, ',');
      case 'Semi':
        _pushToken(TokenType.semicolon, ';');
      case 'Colon':
        _pushToken(TokenType.colon, ':');
      case 'ColonColon':
        // No dedicated type for `::` — encode as Colon with value
        // `::` so the parser can dispatch by value.
        _pushToken(TokenType.colon, '::');
      case 'Dot':
        _pushToken(TokenType.dot, '.');
      case 'Int':
        final text = _textBuffer.toString();
        _textBuffer.clear();
        _pushToken(TokenType.number, text);
      case 'String':
        final text = _textBuffer.toString();
        _textBuffer.clear();
        _pushToken(TokenType.string, text);
      case 'Name':
        final text = _textBuffer.toString();
        _textBuffer.clear();
        final kind = _classifyNameToken(text);
        // Record this name so the `/` interceptor can ask the oracle
        // "is this a local?", regardless of keyword status.
        _lastName = text;
        _pushToken(kind, text);
        // If the immediately-preceding emit was a `<<` Op at
        // expression-start, this name's lexeme is the heredoc tag.
        // Queue the opener (FIFO); `finalize` rewrites the Op into a
        // String and removes this Name once the body is captured.
        if (priorCandidate != null) {
          final lexemeKindOk =
              kind == TokenType.name || kind == TokenType.keyword;
          if (lexemeKindOk && _isHeredocTag(text)) {
            final tagIdx = _tokens.length - 1;
            final variant = switch (_tokens[priorCandidate].value) {
              '<<-' => HeredocVariant.dashIndent,
              '<<~' => HeredocVariant.tildeIndent,
              _ => HeredocVariant.plain,
            };
            _pendingHeredocs.add(_PendingHeredoc(
                tag: text,
                opIdx: priorCandidate,
                tagIdx: tagIdx,
                variant: variant));
          }
        }
      case 'Regex':
        // The buffer holds `body/` or `body/flags`; prepend the
        // leading `/` for the verbatim source shape of the literal.
        final text = _textBuffer.toString();
        _textBuffer.clear();
        _pushToken(TokenType.string, '/$text');
      case 'PercentW':
      case 'PercentQ':
      case 'PercentI':
      case 'PercentBigI':
      case 'PercentR':
      case 'PercentS':
      case 'PercentX':
        // Percent literals carry the verbatim source as a String; the
        // parser dispatches on the leading `%` + type letter.
        final text = _textBuffer.toString();
        _textBuffer.clear();
        _pushToken(TokenType.string, text);
      case 'Backtick':
        // The buffer holds the body without backticks; re-wrap so the
        // parser can dispatch on the leading backtick.
        final body = _textBuffer.toString();
        _textBuffer.clear();
        _pushToken(TokenType.string, '`$body`');
      case 'Op':
        final text = _textBuffer.toString();
        _textBuffer.clear();
        final kind = _classifyOpToken(text);
        // Accept `<<`, `<<-`, `<<~` as heredoc openers when the
        // lex-state is expression-start.
        final isHeredocOpen = (text == '<<' ||
                text == '<<-' ||
                text == '<<~') &&
            (prevState == LexState.exprBeg || prevState == LexState.exprMid);
        _pushToken(kind, text);
        // Arm the heredoc detector: the very next emitted token is
        // examined as a possible tag.
        if (isHeredocOpen) {
          _heredocOpCandidate = _tokens.length - 1;
        }
      // coverage:ignore-start
      // PROOF: unreachable — the TOML emits exactly the 26 handled
      // kinds (enumerated mechanically from the embedded machine).
      default:
        _diagnostics.add(Diagnostic(
            code: 'unknown-emit-kind:$kindName', line: _line, column: _column));
      // coverage:ignore-end
    }
  }

  /// Push one token, advancing lex-state first, snapshotting the
  /// whitespace flag, and resetting the token start position.
  void _pushToken(String type, String value) {
    // Transition BEFORE pushing so the next `/` interceptor sees the
    // up-to-date state.
    _lexState = _nextLexState(_lexState, type, value);
    final hadWs = _whitespacePending;
    _whitespacePending = false;
    _tokens.add(Token(
        type: type,
        value: value,
        line: _tokenStartLine,
        column: _tokenStartColumn));
    _whitespaceBeforeToken.add(hadWs);
    // Reset start position so the next immediate-emit token gets the
    // current source position, not the prior token's start.
    _tokenStartLine = _line;
    _tokenStartColumn = _column;
  }

  /// The one engine every token-fusion pass runs on: fold runs of
  /// adjacent tokens in a single left-to-right sweep, in place.
  ///
  /// Two cursors walk the same list. `r` reads the next unexamined
  /// token; `w` counts the already-settled tokens, packed in
  /// `tokens[..w]`. The last settled token is the left half the pass
  /// tries to extend. Every token is read once and moved at most
  /// once, so the pass is O(n).
  void _fuseAdjacent(int followers, _AfterFusion after,
      Token? Function(Token, List<Token>, List<bool>) fuse) {
    assert(followers >= 1 && followers <= _maxFollowers);
    final tokens = _tokens;
    final ws = _whitespaceBeforeToken;
    final n = tokens.length;
    var w = 0;
    var r = 0;
    // `moveOn`: the token just fused may not be extended again.
    var sealed = false;
    while (r < n) {
      if (w > 0 && !sealed && r + followers <= n) {
        final gaps = List<bool>.filled(followers, false);
        for (var k = 0; k < followers; k++) {
          gaps[k] = r + k < ws.length ? ws[r + k] : false;
        }
        final fused =
            fuse(tokens[w - 1], tokens.sublist(r, r + followers), gaps);
        if (fused != null) {
          tokens[w - 1] = fused;
          r += followers;
          sealed = after == _AfterFusion.moveOn;
          continue;
        }
      }
      if (w != r) {
        final tmp = tokens[w];
        tokens[w] = tokens[r];
        tokens[r] = tmp;
        if (r < ws.length) {
          ws[w] = ws[r];
        }
      }
      w += 1;
      r += 1;
      sealed = false;
    }
    tokens.length = w;
    // Drop the flags of the folded tokens (slots `w..n`), keeping any
    // flags beyond `n` in place.
    if (ws.length >= n) {
      ws.removeRange(w, n);
    } else if (ws.length > w) {
      ws.length = w;
    }
  }

  /// Fuse radix-prefixed integer literals (`0x1F`, `0b1010`, `0o17`,
  /// `0d10`) into a single `Number` token. Pre-1.0 Ruby; no era gating.
  void _fuseRadixIntegers() {
    _fuseAdjacent(1, _AfterFusion.moveOn, (a, f, gap) {
      final b = f[0];
      final fuses = a.type == TokenType.number &&
          a.value == '0' &&
          b.type == TokenType.name &&
          _isRadixIntegerBody(b.value) &&
          a.line == b.line &&
          !gap[0];
      return fuses ? _fusedToken(a, TokenType.number, '0${b.value}') : null;
    });
  }

  /// Fuse float-literal token sequences (`1.5`, `1e10`, `1.5e-3`)
  /// into a single `Number` token. Pre-1.0 Ruby; no era gating.
  void _fuseFloatLiterals() {
    // Step 1: `Int Dot Int` fuses to `Number("X.Y")`.
    _fuseAdjacent(2, _AfterFusion.retry, (a, f, gap) {
      final b = f[0];
      final c = f[1];
      final fuses = a.type == TokenType.number &&
          _isIntegerLexeme(a.value) &&
          b.type == TokenType.dot &&
          c.type == TokenType.number &&
          _isIntegerLexeme(c.value) &&
          a.line == b.line &&
          b.line == c.line &&
          !gap[0] &&
          !gap[1];
      return fuses
          ? _fusedToken(a, TokenType.number, '${a.value}.${c.value}')
          : null;
    });
    // Step 2: `Number Name(e<digits>)` fuses trailing scientific notation.
    _fuseAdjacent(1, _AfterFusion.retry, (a, f, gap) {
      final b = f[0];
      final fuses = a.type == TokenType.number &&
          b.type == TokenType.name &&
          _isUnsignedExponentLexeme(b.value) &&
          a.line == b.line &&
          !gap[0];
      return fuses
          ? _fusedToken(a, TokenType.number, '${a.value}${b.value}')
          : null;
    });
    // Step 3: `Number Name("e"|"E") (Plus|Minus) Int` fuses the
    // trailing signed exponent.
    _fuseAdjacent(3, _AfterFusion.retry, (a, f, gap) {
      final b = f[0];
      final c = f[1];
      final d = f[2];
      final fuses = a.type == TokenType.number &&
          b.type == TokenType.name &&
          (b.value == 'e' || b.value == 'E') &&
          ((c.type == TokenType.plus && c.value == '+') ||
              (c.type == TokenType.minus && c.value == '-')) &&
          d.type == TokenType.number &&
          _isIntegerLexeme(d.value) &&
          a.line == b.line &&
          b.line == c.line &&
          c.line == d.line &&
          !gap[0] &&
          !gap[1] &&
          !gap[2];
      return fuses
          ? _fusedToken(
              a, TokenType.number, '${a.value}${b.value}${c.value}${d.value}')
          : null;
    });
  }

  /// Fold `>>` and `>>=`. Pre-1.0 Ruby; no era gating. Must run
  /// before [_fuseCompoundAssigns].
  void _fuseRightShifts() {
    _fuseAdjacent(1, _AfterFusion.retry, (a, f, gap) {
      final b = f[0];
      if (!(a.type == TokenType.name && a.value == '>')) {
        return null;
      }
      final String value;
      if (b.type == TokenType.name && b.value == '>') {
        value = '>>';
      } else if (b.type == TokenType.name && b.value == '>=') {
        value = '>>=';
      } else {
        return null;
      }
      return a.line == b.line && !gap[0]
          ? _fusedToken(a, TokenType.name, value)
          : null;
    });
  }

  /// Fuse compound-assignment operators (`+=`, `-=`, `*=`, `/=`,
  /// `||=`, `&&=`, `%=`, `**=`, `<<=`, `&=`, `|=`, `^=`) into a
  /// single Name-typed token. Pre-1.0 Ruby; no era gating.
  void _fuseCompoundAssigns() {
    _fuseAdjacent(1, _AfterFusion.retry, (a, f, gap) {
      final String leftLexeme;
      if (a.type == TokenType.plus) {
        leftLexeme = '+';
      } else if (a.type == TokenType.minus) {
        leftLexeme = '-';
      } else if (a.type == TokenType.star) {
        leftLexeme = '*';
      } else if (a.type == TokenType.slash) {
        leftLexeme = '/';
      } else if (a.type == TokenType.name &&
          (a.value == '||' ||
              a.value == '&&' ||
              a.value == '%' ||
              a.value == '**' ||
              a.value == '<<' ||
              a.value == '&' ||
              a.value == '|' ||
              a.value == '^')) {
        leftLexeme = a.value;
      } else {
        return null;
      }
      final b = f[0];
      final fuses = b.type == TokenType.equals && a.line == b.line && !gap[0];
      return fuses ? _fusedToken(a, TokenType.name, '$leftLexeme=') : null;
    });
  }

  /// Re-tag trailing-modifier keywords (`if`, `unless`, `while`,
  /// `until`) to `if_modifier` etc. when they appear after an
  /// expression-ending token on the same line. Pre-1.0 Ruby.
  ///
  /// Public test-support surface: the differential reference pipeline
  /// calls the production body for passes #18814 did not rewrite.
  void tagModifierKeywords() {
    final n = _tokens.length;
    for (var i = 0; i < n; i++) {
      final t = _tokens[i];
      final isTarget = (t.value == 'if' ||
              t.value == 'unless' ||
              t.value == 'while' ||
              t.value == 'until') &&
          t.type == TokenType.keyword;
      if (!isTarget) {
        continue;
      }
      // Find the preceding non-Newline token (if any).
      var j = -1;
      for (var k = i - 1; k >= 0; k--) {
        if (_tokens[k].type != TokenType.newline) {
          j = k;
          break;
        }
      }
      if (j < 0) {
        continue;
      }
      // Same line? Different line means statement-start, not modifier.
      if (_tokens[j].line != _tokens[i].line) {
        continue;
      }
      // Or a jump keyword with no argument: `return if c`.
      final afterBareJump = _tokens[j].type == TokenType.keyword &&
          (_tokens[j].value == 'return' ||
              _tokens[j].value == 'break' ||
              _tokens[j].value == 'next');
      if (!afterBareJump && !_endsExpression(j)) {
        continue;
      }
      // Re-tag: mutating `value` only — `type` stays Keyword.
      final tok = _tokens[i];
      _tokens[i] = Token(
          type: tok.type,
          value: '${tok.value}_modifier',
          line: tok.line,
          column: tok.column,
          flags: tok.flags,
          typeName: tok.typeName);
    }
  }

  /// Mark where a newline (or a `;`) ends a statement, in four steps.
  ///
  /// Public test-support surface: shared with the differential
  /// reference pipeline.
  void markStatementEnds() {
    _semicolonsEndLines();
    _endRescueClassLists();
    _tagLineStartTokens();
    _endLoneNames();
  }

  /// The `(open, close)` indices of every block-parameter list's `|`
  /// bars: a `|` right after `{` or `do` opens one, and the next `|`
  /// closes it.
  List<(int, int)> _blockParamBars() {
    bool isBar(Token t) => t.type == TokenType.name && t.value == '|';
    final out = <(int, int)>[];
    var i = 0;
    while (i < _tokens.length) {
      final opens = isBar(_tokens[i]) &&
          i > 0 &&
          (_tokens[i - 1].type == TokenType.lbrace ||
              (_tokens[i - 1].type == TokenType.keyword &&
                  _tokens[i - 1].value == 'do'));
      if (opens) {
        var close = -1;
        for (var k = i + 1; k < _tokens.length; k++) {
          if (isBar(_tokens[k])) {
            close = k;
            break;
          }
        }
        if (close < 0) {
          break;
        }
        out.add((i, close));
        i = close;
      }
      i += 1;
    }
    return out;
  }

  /// Step 1: a `;` that separates statements becomes a `Newline`,
  /// except the one that starts a block's block-local names.
  void _semicolonsEndLines() {
    final params = _blockParamBars();
    var nextPair = 0;
    for (var i = 0; i < _tokens.length; i++) {
      while (nextPair < params.length && params[nextPair].$2 < i) {
        nextPair += 1;
      }
      final insideParams = nextPair < params.length &&
          params[nextPair].$1 < i &&
          i < params[nextPair].$2;
      if (_tokens[i].type == TokenType.semicolon && !insideParams) {
        final t = _tokens[i];
        _tokens[i] = Token(
            type: TokenType.newline,
            value: t.value,
            line: t.line,
            column: t.column,
            flags: t.flags,
            typeName: t.typeName);
      }
    }
  }

  /// Insert a synthetic `;` ([statementEnd]) right after each
  /// `tokens[i]` for `i` in `after` (ascending, no repeats), in one
  /// rebuild of the token list.
  void _insertStatementEnds(List<int> after) {
    if (after.isEmpty) {
      return;
    }
    final oldTokens = List<Token>.of(_tokens);
    final oldWs = List<bool>.of(_whitespaceBeforeToken);
    _tokens.clear();
    _whitespaceBeforeToken.clear();
    var p = 0;
    for (var i = 0; i < oldTokens.length; i++) {
      final token = oldTokens[i];
      final insertHere = p < after.length && after[p] == i;
      if (insertHere) {
        p++;
      }
      _tokens.add(token);
      if (i < oldWs.length) {
        _whitespaceBeforeToken.add(oldWs[i]);
      }
      if (insertHere) {
        _tokens.add(Token(
            type: TokenType.semicolon,
            value: statementEnd,
            line: token.line,
            column: token.column + token.value.runes.length,
            flags: TOKEN_SYNTHETIC));
        if (i < oldWs.length) {
          _whitespaceBeforeToken.add(false);
        }
      }
    }
  }

  /// Step 2: end a `rescue` clause's class list at its line break.
  void _endRescueClassLists() {
    bool endsLine(Token t) =>
        t.type == TokenType.newline || t.type == TokenType.eof;
    final ends = <int>[];
    var i = 0;
    while (i < _tokens.length) {
      final isRescue =
          _tokens[i].type == TokenType.keyword && _tokens[i].value == 'rescue';
      if (!isRescue) {
        i += 1;
        continue;
      }
      int? endAt;
      final after = i + 1 < _tokens.length ? _tokens[i + 1] : null;
      if (after != null && endsLine(after)) {
        endAt = i;
      } else {
        var j = i + 1;
        while (j < _tokens.length &&
            _tokens[j].type == TokenType.name &&
            _isIdentifierLike(_tokens[j].value)) {
          final aj = j + 1 < _tokens.length ? _tokens[j + 1] : null;
          if (aj != null && endsLine(aj)) {
            endAt = j;
            break;
          } else if (aj != null && aj.type == TokenType.comma) {
            j += 2;
            while (j < _tokens.length && _tokens[j].type == TokenType.newline) {
              j += 1;
            }
          } else {
            break;
          }
        }
      }
      if (endAt != null) {
        ends.add(endAt);
        i = endAt + 1;
      } else {
        i += 1;
      }
    }
    _insertStatementEnds(ends);
  }

  /// Step 3: re-tag a `[`, `(`, `-` or `+` that starts a statement.
  void _tagLineStartTokens() {
    int? prev;
    var newlineSincePrev = false;
    for (var i = 0; i < _tokens.length; i++) {
      if (_tokens[i].type == TokenType.newline) {
        newlineSincePrev = true;
        continue;
      }
      if (newlineSincePrev && prev != null && _endsExpression(prev)) {
        final t = _tokens[i];
        final String? tag;
        if (t.type == TokenType.lbracket && t.value == '[') {
          tag = lineStartLBracket;
        } else if (t.type == TokenType.lparen && t.value == '(') {
          tag = lineStartLParen;
        } else if (t.type == TokenType.minus && t.value == '-') {
          tag = lineStartMinus;
        } else if (t.type == TokenType.plus && t.value == '+') {
          tag = lineStartPlus;
        } else {
          tag = null;
        }
        if (tag != null) {
          _tokens[i] = Token(
              type: t.type,
              value: tag,
              line: t.line,
              column: t.column,
              flags: t.flags,
              typeName: t.typeName);
        }
      }
      prev = i;
      newlineSincePrev = false;
    }
  }

  /// Step 4: end a statement that is one name alone on its line, and
  /// the argument list of a keyword that ends its line.
  void _endLoneNames() {
    final closingBars = <int>{};
    for (final bar in _blockParamBars()) {
      closingBars.add(bar.$2);
    }
    final ends = <int>[];
    for (var i = 0; i < _tokens.length; i++) {
      if (_endsItsStatement(i, closingBars)) {
        ends.add(i);
      }
    }
    _insertStatementEnds(ends);
  }

  /// Whether `tokens[i]` gets a synthetic `;` in step 4: a name or
  /// keyword that ends its line where that ends its statement,
  /// followed by a line that could otherwise be read as its argument.
  bool _endsItsStatement(int i, Set<int> closingBars) {
    final t = _tokens[i];
    final bool isSuper;
    if (t.type == TokenType.name && _isIdentifierLike(t.value)) {
      isSuper = false;
    } else if (t.type == TokenType.keyword) {
      if (t.value == 'yield' ||
          t.value == 'return' ||
          t.value == 'break' ||
          t.value == 'next') {
        isSuper = false;
      } else if (t.value == 'super') {
        isSuper = true;
      } else {
        return false;
      }
    } else {
      return false;
    }
    if (i + 1 >= _tokens.length || _tokens[i + 1].type != TokenType.newline) {
      return false;
    }
    // The token before.
    var p = i;
    while (p > 0 && _tokens[p - 1].type == TokenType.newline) {
      p -= 1;
    }
    final bool placed;
    if (isSuper) {
      // Not a method name: `obj.super`, `obj&.super`, `A::super`,
      // `:super`, `def super`, `alias super …`.
      if (i == 0) {
        placed = true;
      } else {
        final pt = _tokens[i - 1];
        placed = !((pt.type == TokenType.dot || pt.type == TokenType.colon) ||
            (pt.type == TokenType.name && pt.value == '&.') ||
            (pt.type == TokenType.keyword &&
                (pt.value == 'def' ||
                    pt.value == 'alias' ||
                    pt.value == 'undef')));
      }
    } else if (p == 0) {
      placed = true; // the first token of the file
    } else if (p < i) {
      // First on its line: the line before ended a statement, or
      // opened one (`do` newline `foo`).
      placed = _endsExpression(p - 1) || _opensStatement(p - 1, closingBars);
    } else {
      // Something precedes it on its own line, so it starts a
      // statement only right after a token that opens one.
      placed = _opensStatement(i - 1, closingBars);
    }
    if (!placed) {
      return false;
    }
    // The token after: one that could start an argument.
    var next = -1;
    for (var k = i + 1; k < _tokens.length; k++) {
      if (_tokens[k].type != TokenType.newline) {
        next = k;
        break;
      }
    }
    if (next < 0) {
      return false;
    }
    final nt = _tokens[next];
    if (nt.type == TokenType.eof ||
        nt.type == TokenType.rparen ||
        nt.type == TokenType.rbracket ||
        nt.type == TokenType.rbrace ||
        nt.type == TokenType.dot) {
      return false;
    }
    if (nt.type == TokenType.keyword) {
      return !(nt.value == 'end' ||
          nt.value == 'else' ||
          nt.value == 'elsif' ||
          nt.value == 'when' ||
          nt.value == 'in' ||
          nt.value == 'rescue' ||
          nt.value == 'ensure' ||
          nt.value == 'then' ||
          nt.value == 'do');
    }
    if (nt.type == TokenType.name) {
      return nt.value != '&.';
    }
    return true;
  }

  /// Whether a statement starts right after `tokens[j]`, wherever the
  /// next token is.
  bool _opensStatement(int j, Set<int> closingBars) {
    final t = _tokens[j];
    if (t.type == TokenType.semicolon || t.type == TokenType.lbrace) {
      return true;
    }
    if (t.type == TokenType.keyword) {
      return (t.value == 'do' ||
              t.value == 'then' ||
              t.value == 'else' ||
              t.value == 'begin' ||
              t.value == 'ensure' ||
              t.value == 'rescue') &&
          !_followsMethodCallDot(j);
    }
    if (t.type == TokenType.name) {
      return closingBars.contains(j);
    }
    return false;
  }

  /// Whether `tokens[j]` is spelled where a method name goes, right
  /// after `.`, `&.` or `::`, so a keyword there names a method.
  bool _followsMethodCallDot(int j) {
    if (j <= 0) {
      return false;
    }
    final pt = _tokens[j - 1];
    return pt.type == TokenType.dot ||
        pt.type == TokenType.colon ||
        (pt.type == TokenType.name && pt.value == '&.');
  }

  /// Whether `tokens[j]` can end an expression: a literal, a name, a
  /// closing bracket, or one of the value keywords.
  bool _endsExpression(int j) {
    final t = _tokens[j];
    if (t.type == TokenType.number ||
        t.type == TokenType.string ||
        t.type == TokenType.rparen ||
        t.type == TokenType.rbracket ||
        t.type == TokenType.rbrace) {
      return true;
    }
    if (t.type == TokenType.name) {
      return _isIdentifierLike(t.value);
    }
    if (t.type == TokenType.keyword) {
      return t.value == 'nil' ||
          t.value == 'true' ||
          t.value == 'false' ||
          t.value == 'self' ||
          t.value == 'end' ||
          t.value == 'super' ||
          t.value == 'yield';
    }
    return false;
  }

  /// 2.1: fold a `Number` token followed (with no whitespace) by a
  /// single-letter `Name("r")` or `Name("i")` into one fused numeric
  /// token — rational (`2r`) and complex (`3i`) literal suffixes.
  void _fuseNumericSuffixes() {
    _fuseAdjacent(1, _AfterFusion.moveOn, (a, f, gap) {
      final b = f[0];
      final fuses = a.type == TokenType.number &&
          b.type == TokenType.name &&
          (b.value == 'r' || b.value == 'i') &&
          a.line == b.line &&
          !gap[0];
      return fuses
          ? _fusedToken(a, TokenType.number, '${a.value}${b.value}')
          : null;
    });
  }

  /// Unconditional: fold adjacent `Dot` tokens into a single
  /// `Name("..")` (inclusive range) or `Name("...")` (exclusive range).
  void _fuseRangeOps() {
    bool adjacent(Token a, Token b, bool gap) => a.line == b.line && !gap;
    // First sweep: pairs of adjacent Dots into `..`, moving past each
    // `..`, so `...` becomes `..` `.` here …
    _fuseAdjacent(1, _AfterFusion.moveOn, (a, f, gap) {
      final bothDots = a.type == TokenType.dot && f[0].type == TokenType.dot;
      return bothDots && adjacent(a, f[0], gap[0])
          ? _fusedToken(a, TokenType.name, '..')
          : null;
    });
    // … and the second sweep folds `..` + Dot into `...`.
    _fuseAdjacent(1, _AfterFusion.moveOn, (a, f, gap) {
      final dotdotDot = a.type == TokenType.name &&
          a.value == '..' &&
          f[0].type == TokenType.dot;
      return dotdotDot && adjacent(a, f[0], gap[0])
          ? _fusedToken(a, TokenType.name, '...')
          : null;
    });
  }

  /// 2.6: tag `..` / `...` range tokens followed by a closer with
  /// [endlessRangeFlag].
  ///
  /// Public test-support surface: shared with the differential
  /// reference pipeline.
  void markEndlessRanges() {
    const closers = <String>{
      TokenType.rparen,
      TokenType.rbracket,
      TokenType.rbrace,
      TokenType.comma,
      TokenType.semicolon,
      TokenType.newline,
      TokenType.eof,
    };
    for (var i = 0; i < _tokens.length; i++) {
      final t = _tokens[i];
      final isRange =
          t.type == TokenType.name && (t.value == '..' || t.value == '...');
      if (!isRange) {
        continue;
      }
      final nextKind =
          i + 1 < _tokens.length ? _tokens[i + 1].type : TokenType.eof;
      if (closers.contains(nextKind)) {
        final prev = t.flags ?? 0;
        _tokens[i] = Token(
            type: t.type,
            value: t.value,
            line: t.line,
            column: t.column,
            flags: prev | endlessRangeFlag,
            typeName: t.typeName);
      }
    }
  }

  /// 2.7: tag Name tokens whose lexeme is `_1` through `_9` with
  /// [numberedBlockParamFlag].
  ///
  /// Public test-support surface: shared with the differential
  /// reference pipeline.
  void markNumberedBlockParams() {
    for (var i = 0; i < _tokens.length; i++) {
      final tok = _tokens[i];
      if (tok.type == TokenType.name && _isNumberedBlockParam(tok.value)) {
        final prev = tok.flags ?? 0;
        _tokens[i] = Token(
            type: tok.type,
            value: tok.value,
            line: tok.line,
            column: tok.column,
            flags: prev | numberedBlockParamFlag,
            typeName: tok.typeName);
      }
    }
  }

  /// 2.3: fold adjacent `Name("&")` + `Dot(".")` tokens into a single
  /// `Name("&.")` (safe-nav opener).
  void _fuseSafeNav() {
    _fuseAdjacent(1, _AfterFusion.moveOn, (a, f, gap) {
      final b = f[0];
      final fuses = a.value == '&' &&
          a.type == TokenType.name &&
          b.type == TokenType.dot &&
          b.value == '.' &&
          a.line == b.line &&
          !gap[0];
      return fuses ? _fusedToken(a, TokenType.name, '&.') : null;
    });
  }

  /// 1.9.1: fold adjacent `Minus("-")` + `Name(">")` tokens into a
  /// single `Name("->")` (lambda opener).
  void _fuseLambdaArrow() {
    _fuseAdjacent(1, _AfterFusion.moveOn, (a, f, gap) {
      final b = f[0];
      final fuses = a.type == TokenType.minus &&
          a.value == '-' &&
          b.value == '>' &&
          b.type == TokenType.name &&
          a.line == b.line &&
          !gap[0];
      return fuses ? _fusedToken(a, TokenType.name, '->') : null;
    });
  }

  /// The pre-#18814 [_finalizeHeredoc]: it removed the tag `Name` at
  /// once, shifting the tail once per heredoc. Test-support surface,
  /// used when [referenceHeredocs] is set.
  void _refFinalizeHeredoc(_PendingHeredoc h) {
    final rawBody = h.body.toString();
    final body = switch (h.variant) {
      HeredocVariant.plain || HeredocVariant.dashIndent => rawBody,
      HeredocVariant.tildeIndent => _stripCommonLeadingWhitespace(rawBody),
    };
    final prefix = switch (h.variant) {
      HeredocVariant.plain => '<<',
      HeredocVariant.dashIndent => '<<-',
      HeredocVariant.tildeIndent => '<<~',
    };
    final value = '$prefix${h.tag}\n$body${h.tag}';
    // Remove the tag Name first (higher index) so opIdx stays valid.
    if (h.tagIdx < _tokens.length) {
      _tokens.removeAt(h.tagIdx);
      if (h.tagIdx < _whitespaceBeforeToken.length) {
        _whitespaceBeforeToken.removeAt(h.tagIdx);
      }
    }
    if (h.opIdx < _tokens.length) {
      final line = _tokens[h.opIdx].line;
      final column = _tokens[h.opIdx].column;
      _tokens[h.opIdx] = Token(
          type: TokenType.string, value: value, line: line, column: column);
    }
  }
}

/// Lex-state transition table. Given the prior state, the kind of
/// token just emitted, and its lexeme, return the new state.
LexState _nextLexState(LexState prev, String kind, String value) {
  if (kind == TokenType.keyword) {
    if (value == 'def' ||
        value == 'class' ||
        value == 'module' ||
        value == 'alias' ||
        value == 'undef') {
      return LexState.exprFname;
    }
    if (value == 'self' ||
        value == 'nil' ||
        value == 'true' ||
        value == 'false') {
      return LexState.exprEnd;
    }
    return LexState.exprBeg;
  }
  if (kind == TokenType.name) {
    return LexState.exprArg;
  }
  if (kind == TokenType.number || kind == TokenType.string) {
    return LexState.exprEnd;
  }
  if (kind == TokenType.rparen ||
      kind == TokenType.rbracket ||
      kind == TokenType.rbrace) {
    return LexState.exprEnd;
  }
  if (kind == TokenType.lparen ||
      kind == TokenType.lbracket ||
      kind == TokenType.lbrace ||
      kind == TokenType.comma ||
      kind == TokenType.semicolon ||
      kind == TokenType.newline) {
    return LexState.exprBeg;
  }
  if (kind == TokenType.plus ||
      kind == TokenType.minus ||
      kind == TokenType.star ||
      kind == TokenType.slash ||
      kind == TokenType.equals ||
      kind == TokenType.equalsEquals ||
      kind == TokenType.bang) {
    return LexState.exprMid;
  }
  if (kind == TokenType.dot) {
    return LexState.exprDot;
  }
  if (kind == TokenType.colon) {
    return LexState.exprBeg;
  }
  if (kind == TokenType.eof) {
    return prev;
  }
  return prev;
}

/// Parse `verb(arg)` or `verb` into `(verb, arg?)`.
(String, String?) _splitVerbArg(String s) {
  final open = s.indexOf('(');
  if (open >= 0) {
    final close = s.lastIndexOf(')');
    if (close > open) {
      return (s.substring(0, open), s.substring(open + 1, close));
    }
  }
  return (s, null);
}

/// Decode `\n`, `\t`, `\r`, `\\`, `\"`, `\'` inside an action-string
/// argument. Anything else passes through with the backslash.
String _decodeActionLiteral(String s) {
  final out = StringBuffer();
  final chars = s.runes.toList();
  var i = 0;
  while (i < chars.length) {
    final c = chars[i];
    if (c == 0x5C) {
      i += 1;
      if (i >= chars.length) {
        // coverage:ignore-start
        // PROOF: unreachable — no TOML action argument ends with a
        // lone backslash (enumerated mechanically).
        out.writeCharCode(0x5C);
        break;
        // coverage:ignore-end
      }
      final e = chars[i];
      switch (e) {
        case 0x6E:
          out.write('\n');
        case 0x74:
          out.write('\t');
        case 0x72:
          out.write('\r');
        case 0x5C:
          out.writeCharCode(0x5C);
        // coverage:ignore-start
        // PROOF: unreachable — TOML action arguments only ever carry
        // the `\n`, `\r`, `\t`, `\\` escapes (enumerated mechanically
        // from the embedded machine); `\"`, `\'`, and anything else
        // never occur.
        case 0x22:
          out.write('"');
        case 0x27:
          out.write("'");
        default:
          out.writeCharCode(0x5C);
          out.writeCharCode(e);
        // coverage:ignore-end
      }
      i += 1;
    } else {
      out.writeCharCode(c);
      i += 1;
    }
  }
  return out.toString();
}

/// Identifiers that are reserved keywords vs ordinary names.
String _classifyNameToken(String text) {
  return _isRubyKeyword(text) ? TokenType.keyword : TokenType.name;
}

/// Map operator lexemes to their dedicated [TokenType] where one
/// exists. Operators without a dedicated kind land on
/// [TokenType.name] with the lexeme preserved in the value.
String _classifyOpToken(String text) {
  return switch (text) {
    '+' => TokenType.plus,
    '-' => TokenType.minus,
    '*' => TokenType.star,
    '/' => TokenType.slash,
    '=' => TokenType.equals,
    '==' => TokenType.equalsEquals,
    '!' => TokenType.bang,
    _ => TokenType.name,
  };
}

/// True iff `era` is the same as or newer than `min`.
///
/// Compares the two era strings against [eraVersions]
/// (chronological order). Unknown era strings sort as the baseline
/// `1.8` to match the lexer's default.
bool _eraAtLeast(String era, String min) {
  int normalise(String v) {
    final needle = v.isEmpty ? '1.8' : v;
    var idx = eraVersions.indexOf(needle);
    // coverage:ignore-start
    // PROOF: unreachable — construction rejects unknown eras (and
    // canonicalizes `''` to `'1.8'`), and every `min` argument is a
    // known table entry, so the lookup never misses.
    if (idx < 0) {
      idx = eraVersions.indexOf('1.8');
      if (idx < 0) {
        idx = 0;
      }
    }
    // coverage:ignore-end
    return idx;
  }

  return normalise(era) >= normalise(min);
}

/// Flag bit set on the [Token.flags] field for Name tokens that match
/// the `_<digit>` numbered-block-param pattern (Ruby 2.7+).
const int numberedBlockParamFlag = 1 << 8;

/// Flag bit set on [Token.flags] for range tokens (`..` / `...`)
/// under era ≥ 2.6 when followed by a closer token.
const int endlessRangeFlag = 1 << 9;

/// What a fusion pass does after folding tokens into the one before
/// them; see `RubyLexer._fuseAdjacent`.
enum _AfterFusion {
  /// The fused token is tried again as the left half of the next match.
  retry,

  /// The scan moves past the fused token.
  moveOn,
}

/// The most tokens a fusion pass folds into the one before them (the
/// signed exponent: `e` `+` `3` after the mantissa).
const int _maxFollowers = 3;

/// The token a fusion pass leaves in place of the tokens it folded:
/// the left token's position, a new type and value, and no type name
/// or flags.
Token _fusedToken(Token left, String type, String value) {
  return Token(type: type, value: value, line: left.line, column: left.column);
}

/// Remove `v[i]` for every `i` in `sorted` (ascending, no repeats) in
/// one pass. Indices past the end are ignored.
void _removeSortedIndices<T>(List<T> v, List<int> sorted) {
  var w = 0;
  var s = 0;
  for (var idx = 0; idx < v.length; idx++) {
    if (s < sorted.length && sorted[s] == idx) {
      s++;
    } else {
      if (w != idx) {
        v[w] = v[idx];
      }
      w++;
    }
  }
  v.length = w;
}

/// True iff `s` is a pure integer-shaped lexeme (digits and
/// underscore separators only, no dot or exponent).
bool _isIntegerLexeme(String s) {
  if (s.isEmpty) {
    return false;
  }
  for (var i = 0; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (!(c >= 0x30 && c <= 0x39) && c != 0x5F) {
      return false;
    }
  }
  return true;
}

/// True if `s` is `_1`, `_2`, …, `_9` exactly.
bool _isNumberedBlockParam(String s) {
  return s.length == 2 &&
      s.codeUnitAt(0) == 0x5F &&
      s.codeUnitAt(1) >= 0x31 &&
      s.codeUnitAt(1) <= 0x39;
}

/// True iff `s` is the body of a radix-prefixed integer (the part
/// that ends up as a Name token after the lexer splits `0xDEAD` into
/// `Int("0")` + `Name("xDEAD")`).
bool _isRadixIntegerBody(String s) {
  if (s.isEmpty) {
    return false;
  }
  final prefix = s.codeUnitAt(0);
  var sawDigit = false;
  bool Function(int) digit;
  switch (prefix) {
    case 0x78:
    case 0x58:
      digit = (c) =>
          (c >= 0x30 && c <= 0x39) ||
          (c >= 0x61 && c <= 0x66) ||
          (c >= 0x41 && c <= 0x46);
    case 0x62:
    case 0x42:
      digit = (c) => c == 0x30 || c == 0x31;
    case 0x6F:
    case 0x4F:
      digit = (c) => c >= 0x30 && c <= 0x37;
    case 0x64:
    case 0x44:
      digit = (c) => c >= 0x30 && c <= 0x39;
    default:
      return false;
  }
  for (var i = 1; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (digit(c)) {
      sawDigit = true;
    } else if (c != 0x5F) {
      return false;
    }
  }
  return sawDigit;
}

/// True iff `s` looks like an unsigned exponent suffix: starts with
/// `e` or `E`, followed by one or more digits (or underscores).
bool _isUnsignedExponentLexeme(String s) {
  if (s.length < 2) {
    return false;
  }
  final first = s.codeUnitAt(0);
  if (first != 0x65 && first != 0x45) {
    return false;
  }
  var sawDigit = false;
  for (var i = 1; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (c >= 0x30 && c <= 0x39) {
      sawDigit = true;
    } else if (c != 0x5F) {
      return false;
    }
  }
  return sawDigit;
}

/// True iff `s` is a valid heredoc tag: non-empty identifier (ASCII
/// letters / digits / underscore, not starting with a digit).
bool _isHeredocTag(String s) {
  if (s.isEmpty) {
    return false;
  }
  bool first(int c) =>
      (c >= 0x41 && c <= 0x5A) || (c >= 0x61 && c <= 0x7A) || c == 0x5F;
  if (!first(s.codeUnitAt(0))) {
    return false;
  }
  for (var i = 1; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (!first(c) && !(c >= 0x30 && c <= 0x39)) {
      return false;
    }
  }
  return true;
}

/// Rust's `char::is_whitespace` set (the Unicode White_Space
/// property, 25 code points). Dart's `trim` trims this set PLUS
/// U+FEFF (probe-verified over all scalars), so the helpers below
/// implement Rust's trim exactly instead of calling Dart's.
const Set<int> _rustWs = <int>{
  0x09,
  0x0A,
  0x0B,
  0x0C,
  0x0D,
  0x20,
  0x85,
  0xA0,
  0x1680,
  0x2000,
  0x2001,
  0x2002,
  0x2003,
  0x2004,
  0x2005,
  0x2006,
  0x2007,
  0x2008,
  0x2009,
  0x200A,
  0x2028,
  0x2029,
  0x202F,
  0x205F,
  0x3000,
};

/// Rust `str::trim_start` exactly. All 25 whitespace code points are
/// in the BMP, so a code-unit scan is exact.
String _trimStartRust(String s) {
  var i = 0;
  while (i < s.length && _rustWs.contains(s.codeUnitAt(i))) {
    i++;
  }
  return i == 0 ? s : s.substring(i);
}

/// Rust `str::trim(_).is_empty()` exactly.
bool _isBlankRust(String s) {
  for (var i = 0; i < s.length; i++) {
    if (!_rustWs.contains(s.codeUnitAt(i))) {
      return false;
    }
  }
  return true;
}

/// Rust `str::lines` exactly: split on `\n`, strip one trailing `\r`
/// per line, no trailing empty segment.
List<String> _rustLines(String body) {
  final out = <String>[];
  var start = 0;
  while (start < body.length) {
    var end = start;
    while (end < body.length && body.codeUnitAt(end) != 0x0A) {
      end++;
    }
    var line = body.substring(start, end);
    if (line.endsWith('\r')) {
      line = line.substring(0, line.length - 1);
    }
    out.add(line);
    if (end < body.length) {
      start = end + 1;
    } else {
      break;
    }
  }
  return out;
}

/// Strip the common leading-whitespace prefix from every non-empty
/// line of `body` (mirrors Ruby's `<<~` semantics). Empty lines do
/// not contribute to the prefix length. Final trailing newline (if
/// any) is preserved.
String _stripCommonLeadingWhitespace(String body) {
  var prefixLen = -1;
  for (final line in _rustLines(body)) {
    if (_isBlankRust(line)) {
      continue;
    }
    var n = 0;
    while (n < line.length &&
        (line.codeUnitAt(n) == 0x20 || line.codeUnitAt(n) == 0x09)) {
      n++;
    }
    if (prefixLen < 0 || n < prefixLen) {
      prefixLen = n;
    }
  }
  if (prefixLen <= 0) {
    return body;
  }
  final out = StringBuffer();
  var start = 0;
  while (start < body.length) {
    var end = start;
    while (end < body.length && body.codeUnitAt(end) != 0x0A) {
      end++;
    }
    final line = body.substring(start, end);
    if (_isBlankRust(line)) {
      out.write(line);
    } else {
      var stripped = line;
      for (var k = 0; k < prefixLen; k++) {
        if (stripped.isNotEmpty &&
            (stripped.codeUnitAt(0) == 0x20 ||
                stripped.codeUnitAt(0) == 0x09)) {
          stripped = stripped.substring(1);
        } else {
          break;
        }
      }
      out.write(stripped);
    }
    if (end < body.length) {
      out.write('\n');
      start = end + 1;
    } else {
      start = end;
    }
  }
  return out.toString();
}

/// Ruby reserved keywords.
bool _isRubyKeyword(String s) {
  return _rubyKeywords.contains(s);
}

const Set<String> _rubyKeywords = <String>{
  'BEGIN',
  'END',
  'alias',
  'and',
  'begin',
  'break',
  'case',
  'class',
  'def',
  'defined?',
  'do',
  'else',
  'elsif',
  'end',
  'ensure',
  'false',
  'for',
  'if',
  'in',
  'module',
  'next',
  'nil',
  'not',
  'or',
  'redo',
  'rescue',
  'retry',
  'return',
  'self',
  'super',
  'then',
  'true',
  'undef',
  'unless',
  'until',
  'when',
  'while',
  'yield',
};

/// The value `tag_line_start_tokens` gives a `[` that opens a new
/// statement (its type stays `LBracket`).
const String lineStartLBracket = '[ line start';

/// The value for a `(` that opens a new statement.
const String lineStartLParen = '( line start';

/// The value for a `-` that starts a new statement.
const String lineStartMinus = '- line start';

/// The value for a `+` that starts a new statement.
const String lineStartPlus = '+ line start';

/// The synthetic token `mark_statement_ends` inserts where a newline
/// ends a statement the grammar would otherwise continue: a
/// `Semicolon` token spelled `;`.
const String statementEnd = ';';

/// What the source wrote for a token, undoing
/// `mark_statement_ends`: `null` for a synthetic statement end, the
/// bare `[`, `(`, `-` or `+` for a line-start tag, and the token's own
/// value otherwise.
String? sourceSpelling(Token token) {
  if ((token.flags ?? 0) & TOKEN_SYNTHETIC != 0) {
    return null;
  }
  final v = token.value;
  if (v == lineStartLBracket) {
    return '[';
  }
  if (v == lineStartLParen) {
    return '(';
  }
  if (v == lineStartMinus) {
    return '-';
  }
  if (v == lineStartPlus) {
    return '+';
  }
  return v;
}

/// Whether a `Name` token's value spells an identifier or a sigil
/// variable rather than one of the operators the lexer leaves on
/// `Name` tokens.
bool _isIdentifierLike(String value) {
  if (value.isEmpty) {
    return false;
  }
  final first = value.runes.first;
  return _isAlphanumeric(first) ||
      first == 0x5F ||
      first == 0x40 ||
      first == 0x24;
}

/// Rust `char::is_alphanumeric` exactly, via the empirically derived
/// range table below (generated by compiling a Rust probe over all
/// scalars; 844 ranges).
bool _isAlphanumeric(int cp) {
  var lo = 0;
  var hi = _alphaNumRanges.length - 1;
  while (lo <= hi) {
    final mid = (lo + hi) >> 1;
    final r = _alphaNumRanges[mid];
    if (cp < r[0]) {
      hi = mid - 1;
    } else if (cp > r[1]) {
      lo = mid + 1;
    } else {
      return true;
    }
  }
  return false;
}

/// Rust `char::is_alphanumeric` as closed ranges, generated by a
/// Rust probe over every scalar (`char::from_u32(0..0x110000)`).
const _alphaNumRanges = <List<int>>[
  [0x30, 0x39],
  [0x41, 0x5A],
  [0x61, 0x7A],
  [0xAA, 0xAA],
  [0xB2, 0xB3],
  [0xB5, 0xB5],
  [0xB9, 0xBA],
  [0xBC, 0xBE],
  [0xC0, 0xD6],
  [0xD8, 0xF6],
  [0xF8, 0x2C1],
  [0x2C6, 0x2D1],
  [0x2E0, 0x2E4],
  [0x2EC, 0x2EC],
  [0x2EE, 0x2EE],
  [0x345, 0x345],
  [0x363, 0x374],
  [0x376, 0x377],
  [0x37A, 0x37D],
  [0x37F, 0x37F],
  [0x386, 0x386],
  [0x388, 0x38A],
  [0x38C, 0x38C],
  [0x38E, 0x3A1],
  [0x3A3, 0x3F5],
  [0x3F7, 0x481],
  [0x48A, 0x52F],
  [0x531, 0x556],
  [0x559, 0x559],
  [0x560, 0x588],
  [0x5B0, 0x5BD],
  [0x5BF, 0x5BF],
  [0x5C1, 0x5C2],
  [0x5C4, 0x5C5],
  [0x5C7, 0x5C7],
  [0x5D0, 0x5EA],
  [0x5EF, 0x5F2],
  [0x610, 0x61A],
  [0x620, 0x657],
  [0x659, 0x669],
  [0x66E, 0x6D3],
  [0x6D5, 0x6DC],
  [0x6E1, 0x6E8],
  [0x6ED, 0x6FC],
  [0x6FF, 0x6FF],
  [0x710, 0x73F],
  [0x74D, 0x7B1],
  [0x7C0, 0x7EA],
  [0x7F4, 0x7F5],
  [0x7FA, 0x7FA],
  [0x800, 0x817],
  [0x81A, 0x82C],
  [0x840, 0x858],
  [0x860, 0x86A],
  [0x870, 0x887],
  [0x889, 0x88F],
  [0x897, 0x897],
  [0x8A0, 0x8C9],
  [0x8D4, 0x8DF],
  [0x8E3, 0x8E9],
  [0x8F0, 0x93B],
  [0x93D, 0x94C],
  [0x94E, 0x950],
  [0x955, 0x963],
  [0x966, 0x96F],
  [0x971, 0x983],
  [0x985, 0x98C],
  [0x98F, 0x990],
  [0x993, 0x9A8],
  [0x9AA, 0x9B0],
  [0x9B2, 0x9B2],
  [0x9B6, 0x9B9],
  [0x9BD, 0x9C4],
  [0x9C7, 0x9C8],
  [0x9CB, 0x9CC],
  [0x9CE, 0x9CE],
  [0x9D7, 0x9D7],
  [0x9DC, 0x9DD],
  [0x9DF, 0x9E3],
  [0x9E6, 0x9F1],
  [0x9F4, 0x9F9],
  [0x9FC, 0x9FC],
  [0xA01, 0xA03],
  [0xA05, 0xA0A],
  [0xA0F, 0xA10],
  [0xA13, 0xA28],
  [0xA2A, 0xA30],
  [0xA32, 0xA33],
  [0xA35, 0xA36],
  [0xA38, 0xA39],
  [0xA3E, 0xA42],
  [0xA47, 0xA48],
  [0xA4B, 0xA4C],
  [0xA51, 0xA51],
  [0xA59, 0xA5C],
  [0xA5E, 0xA5E],
  [0xA66, 0xA75],
  [0xA81, 0xA83],
  [0xA85, 0xA8D],
  [0xA8F, 0xA91],
  [0xA93, 0xAA8],
  [0xAAA, 0xAB0],
  [0xAB2, 0xAB3],
  [0xAB5, 0xAB9],
  [0xABD, 0xAC5],
  [0xAC7, 0xAC9],
  [0xACB, 0xACC],
  [0xAD0, 0xAD0],
  [0xAE0, 0xAE3],
  [0xAE6, 0xAEF],
  [0xAF9, 0xAFC],
  [0xB01, 0xB03],
  [0xB05, 0xB0C],
  [0xB0F, 0xB10],
  [0xB13, 0xB28],
  [0xB2A, 0xB30],
  [0xB32, 0xB33],
  [0xB35, 0xB39],
  [0xB3D, 0xB44],
  [0xB47, 0xB48],
  [0xB4B, 0xB4C],
  [0xB56, 0xB57],
  [0xB5C, 0xB5D],
  [0xB5F, 0xB63],
  [0xB66, 0xB6F],
  [0xB71, 0xB77],
  [0xB82, 0xB83],
  [0xB85, 0xB8A],
  [0xB8E, 0xB90],
  [0xB92, 0xB95],
  [0xB99, 0xB9A],
  [0xB9C, 0xB9C],
  [0xB9E, 0xB9F],
  [0xBA3, 0xBA4],
  [0xBA8, 0xBAA],
  [0xBAE, 0xBB9],
  [0xBBE, 0xBC2],
  [0xBC6, 0xBC8],
  [0xBCA, 0xBCC],
  [0xBD0, 0xBD0],
  [0xBD7, 0xBD7],
  [0xBE6, 0xBF2],
  [0xC00, 0xC0C],
  [0xC0E, 0xC10],
  [0xC12, 0xC28],
  [0xC2A, 0xC39],
  [0xC3D, 0xC44],
  [0xC46, 0xC48],
  [0xC4A, 0xC4C],
  [0xC55, 0xC56],
  [0xC58, 0xC5A],
  [0xC5C, 0xC5D],
  [0xC60, 0xC63],
  [0xC66, 0xC6F],
  [0xC78, 0xC7E],
  [0xC80, 0xC83],
  [0xC85, 0xC8C],
  [0xC8E, 0xC90],
  [0xC92, 0xCA8],
  [0xCAA, 0xCB3],
  [0xCB5, 0xCB9],
  [0xCBD, 0xCC4],
  [0xCC6, 0xCC8],
  [0xCCA, 0xCCC],
  [0xCD5, 0xCD6],
  [0xCDC, 0xCDE],
  [0xCE0, 0xCE3],
  [0xCE6, 0xCEF],
  [0xCF1, 0xCF3],
  [0xD00, 0xD0C],
  [0xD0E, 0xD10],
  [0xD12, 0xD3A],
  [0xD3D, 0xD44],
  [0xD46, 0xD48],
  [0xD4A, 0xD4C],
  [0xD4E, 0xD4E],
  [0xD54, 0xD63],
  [0xD66, 0xD78],
  [0xD7A, 0xD7F],
  [0xD81, 0xD83],
  [0xD85, 0xD96],
  [0xD9A, 0xDB1],
  [0xDB3, 0xDBB],
  [0xDBD, 0xDBD],
  [0xDC0, 0xDC6],
  [0xDCF, 0xDD4],
  [0xDD6, 0xDD6],
  [0xDD8, 0xDDF],
  [0xDE6, 0xDEF],
  [0xDF2, 0xDF3],
  [0xE01, 0xE3A],
  [0xE40, 0xE46],
  [0xE4D, 0xE4D],
  [0xE50, 0xE59],
  [0xE81, 0xE82],
  [0xE84, 0xE84],
  [0xE86, 0xE8A],
  [0xE8C, 0xEA3],
  [0xEA5, 0xEA5],
  [0xEA7, 0xEB9],
  [0xEBB, 0xEBD],
  [0xEC0, 0xEC4],
  [0xEC6, 0xEC6],
  [0xECD, 0xECD],
  [0xED0, 0xED9],
  [0xEDC, 0xEDF],
  [0xF00, 0xF00],
  [0xF20, 0xF33],
  [0xF40, 0xF47],
  [0xF49, 0xF6C],
  [0xF71, 0xF83],
  [0xF88, 0xF97],
  [0xF99, 0xFBC],
  [0x1000, 0x1036],
  [0x1038, 0x1038],
  [0x103B, 0x1049],
  [0x1050, 0x109D],
  [0x10A0, 0x10C5],
  [0x10C7, 0x10C7],
  [0x10CD, 0x10CD],
  [0x10D0, 0x10FA],
  [0x10FC, 0x1248],
  [0x124A, 0x124D],
  [0x1250, 0x1256],
  [0x1258, 0x1258],
  [0x125A, 0x125D],
  [0x1260, 0x1288],
  [0x128A, 0x128D],
  [0x1290, 0x12B0],
  [0x12B2, 0x12B5],
  [0x12B8, 0x12BE],
  [0x12C0, 0x12C0],
  [0x12C2, 0x12C5],
  [0x12C8, 0x12D6],
  [0x12D8, 0x1310],
  [0x1312, 0x1315],
  [0x1318, 0x135A],
  [0x1369, 0x137C],
  [0x1380, 0x138F],
  [0x13A0, 0x13F5],
  [0x13F8, 0x13FD],
  [0x1401, 0x166C],
  [0x166F, 0x167F],
  [0x1681, 0x169A],
  [0x16A0, 0x16EA],
  [0x16EE, 0x16F8],
  [0x1700, 0x1713],
  [0x171F, 0x1733],
  [0x1740, 0x1753],
  [0x1760, 0x176C],
  [0x176E, 0x1770],
  [0x1772, 0x1773],
  [0x1780, 0x17B3],
  [0x17B6, 0x17C8],
  [0x17D7, 0x17D7],
  [0x17DC, 0x17DC],
  [0x17E0, 0x17E9],
  [0x17F0, 0x17F9],
  [0x1810, 0x1819],
  [0x1820, 0x1878],
  [0x1880, 0x18AA],
  [0x18B0, 0x18F5],
  [0x1900, 0x191E],
  [0x1920, 0x192B],
  [0x1930, 0x1938],
  [0x1946, 0x196D],
  [0x1970, 0x1974],
  [0x1980, 0x19AB],
  [0x19B0, 0x19C9],
  [0x19D0, 0x19DA],
  [0x1A00, 0x1A1B],
  [0x1A20, 0x1A5E],
  [0x1A61, 0x1A74],
  [0x1A80, 0x1A89],
  [0x1A90, 0x1A99],
  [0x1AA7, 0x1AA7],
  [0x1ABF, 0x1AC0],
  [0x1ACC, 0x1ACE],
  [0x1B00, 0x1B33],
  [0x1B35, 0x1B43],
  [0x1B45, 0x1B4C],
  [0x1B50, 0x1B59],
  [0x1B80, 0x1BA9],
  [0x1BAC, 0x1BE5],
  [0x1BE7, 0x1BF1],
  [0x1C00, 0x1C36],
  [0x1C40, 0x1C49],
  [0x1C4D, 0x1C7D],
  [0x1C80, 0x1C8A],
  [0x1C90, 0x1CBA],
  [0x1CBD, 0x1CBF],
  [0x1CE9, 0x1CEC],
  [0x1CEE, 0x1CF3],
  [0x1CF5, 0x1CF6],
  [0x1CFA, 0x1CFA],
  [0x1D00, 0x1DBF],
  [0x1DD3, 0x1DF4],
  [0x1E00, 0x1F15],
  [0x1F18, 0x1F1D],
  [0x1F20, 0x1F45],
  [0x1F48, 0x1F4D],
  [0x1F50, 0x1F57],
  [0x1F59, 0x1F59],
  [0x1F5B, 0x1F5B],
  [0x1F5D, 0x1F5D],
  [0x1F5F, 0x1F7D],
  [0x1F80, 0x1FB4],
  [0x1FB6, 0x1FBC],
  [0x1FBE, 0x1FBE],
  [0x1FC2, 0x1FC4],
  [0x1FC6, 0x1FCC],
  [0x1FD0, 0x1FD3],
  [0x1FD6, 0x1FDB],
  [0x1FE0, 0x1FEC],
  [0x1FF2, 0x1FF4],
  [0x1FF6, 0x1FFC],
  [0x2070, 0x2071],
  [0x2074, 0x2079],
  [0x207F, 0x2089],
  [0x2090, 0x209C],
  [0x2102, 0x2102],
  [0x2107, 0x2107],
  [0x210A, 0x2113],
  [0x2115, 0x2115],
  [0x2119, 0x211D],
  [0x2124, 0x2124],
  [0x2126, 0x2126],
  [0x2128, 0x2128],
  [0x212A, 0x212D],
  [0x212F, 0x2139],
  [0x213C, 0x213F],
  [0x2145, 0x2149],
  [0x214E, 0x214E],
  [0x2150, 0x2189],
  [0x2460, 0x249B],
  [0x24B6, 0x24FF],
  [0x2776, 0x2793],
  [0x2C00, 0x2CE4],
  [0x2CEB, 0x2CEE],
  [0x2CF2, 0x2CF3],
  [0x2CFD, 0x2CFD],
  [0x2D00, 0x2D25],
  [0x2D27, 0x2D27],
  [0x2D2D, 0x2D2D],
  [0x2D30, 0x2D67],
  [0x2D6F, 0x2D6F],
  [0x2D80, 0x2D96],
  [0x2DA0, 0x2DA6],
  [0x2DA8, 0x2DAE],
  [0x2DB0, 0x2DB6],
  [0x2DB8, 0x2DBE],
  [0x2DC0, 0x2DC6],
  [0x2DC8, 0x2DCE],
  [0x2DD0, 0x2DD6],
  [0x2DD8, 0x2DDE],
  [0x2DE0, 0x2DFF],
  [0x2E2F, 0x2E2F],
  [0x3005, 0x3007],
  [0x3021, 0x3029],
  [0x3031, 0x3035],
  [0x3038, 0x303C],
  [0x3041, 0x3096],
  [0x309D, 0x309F],
  [0x30A1, 0x30FA],
  [0x30FC, 0x30FF],
  [0x3105, 0x312F],
  [0x3131, 0x318E],
  [0x3192, 0x3195],
  [0x31A0, 0x31BF],
  [0x31F0, 0x31FF],
  [0x3220, 0x3229],
  [0x3248, 0x324F],
  [0x3251, 0x325F],
  [0x3280, 0x3289],
  [0x32B1, 0x32BF],
  [0x3400, 0x4DBF],
  [0x4E00, 0xA48C],
  [0xA4D0, 0xA4FD],
  [0xA500, 0xA60C],
  [0xA610, 0xA62B],
  [0xA640, 0xA66E],
  [0xA674, 0xA67B],
  [0xA67F, 0xA6EF],
  [0xA717, 0xA71F],
  [0xA722, 0xA788],
  [0xA78B, 0xA7DC],
  [0xA7F1, 0xA805],
  [0xA807, 0xA827],
  [0xA830, 0xA835],
  [0xA840, 0xA873],
  [0xA880, 0xA8C3],
  [0xA8C5, 0xA8C5],
  [0xA8D0, 0xA8D9],
  [0xA8F2, 0xA8F7],
  [0xA8FB, 0xA8FB],
  [0xA8FD, 0xA92A],
  [0xA930, 0xA952],
  [0xA960, 0xA97C],
  [0xA980, 0xA9B2],
  [0xA9B4, 0xA9BF],
  [0xA9CF, 0xA9D9],
  [0xA9E0, 0xA9FE],
  [0xAA00, 0xAA36],
  [0xAA40, 0xAA4D],
  [0xAA50, 0xAA59],
  [0xAA60, 0xAA76],
  [0xAA7A, 0xAABE],
  [0xAAC0, 0xAAC0],
  [0xAAC2, 0xAAC2],
  [0xAADB, 0xAADD],
  [0xAAE0, 0xAAEF],
  [0xAAF2, 0xAAF5],
  [0xAB01, 0xAB06],
  [0xAB09, 0xAB0E],
  [0xAB11, 0xAB16],
  [0xAB20, 0xAB26],
  [0xAB28, 0xAB2E],
  [0xAB30, 0xAB5A],
  [0xAB5C, 0xAB69],
  [0xAB70, 0xABEA],
  [0xABF0, 0xABF9],
  [0xAC00, 0xD7A3],
  [0xD7B0, 0xD7C6],
  [0xD7CB, 0xD7FB],
  [0xF900, 0xFA6D],
  [0xFA70, 0xFAD9],
  [0xFB00, 0xFB06],
  [0xFB13, 0xFB17],
  [0xFB1D, 0xFB28],
  [0xFB2A, 0xFB36],
  [0xFB38, 0xFB3C],
  [0xFB3E, 0xFB3E],
  [0xFB40, 0xFB41],
  [0xFB43, 0xFB44],
  [0xFB46, 0xFBB1],
  [0xFBD3, 0xFD3D],
  [0xFD50, 0xFD8F],
  [0xFD92, 0xFDC7],
  [0xFDF0, 0xFDFB],
  [0xFE70, 0xFE74],
  [0xFE76, 0xFEFC],
  [0xFF10, 0xFF19],
  [0xFF21, 0xFF3A],
  [0xFF41, 0xFF5A],
  [0xFF66, 0xFFBE],
  [0xFFC2, 0xFFC7],
  [0xFFCA, 0xFFCF],
  [0xFFD2, 0xFFD7],
  [0xFFDA, 0xFFDC],
  [0x10000, 0x1000B],
  [0x1000D, 0x10026],
  [0x10028, 0x1003A],
  [0x1003C, 0x1003D],
  [0x1003F, 0x1004D],
  [0x10050, 0x1005D],
  [0x10080, 0x100FA],
  [0x10107, 0x10133],
  [0x10140, 0x10178],
  [0x1018A, 0x1018B],
  [0x10280, 0x1029C],
  [0x102A0, 0x102D0],
  [0x102E1, 0x102FB],
  [0x10300, 0x10323],
  [0x1032D, 0x1034A],
  [0x10350, 0x1037A],
  [0x10380, 0x1039D],
  [0x103A0, 0x103C3],
  [0x103C8, 0x103CF],
  [0x103D1, 0x103D5],
  [0x10400, 0x1049D],
  [0x104A0, 0x104A9],
  [0x104B0, 0x104D3],
  [0x104D8, 0x104FB],
  [0x10500, 0x10527],
  [0x10530, 0x10563],
  [0x10570, 0x1057A],
  [0x1057C, 0x1058A],
  [0x1058C, 0x10592],
  [0x10594, 0x10595],
  [0x10597, 0x105A1],
  [0x105A3, 0x105B1],
  [0x105B3, 0x105B9],
  [0x105BB, 0x105BC],
  [0x105C0, 0x105F3],
  [0x10600, 0x10736],
  [0x10740, 0x10755],
  [0x10760, 0x10767],
  [0x10780, 0x10785],
  [0x10787, 0x107B0],
  [0x107B2, 0x107BA],
  [0x10800, 0x10805],
  [0x10808, 0x10808],
  [0x1080A, 0x10835],
  [0x10837, 0x10838],
  [0x1083C, 0x1083C],
  [0x1083F, 0x10855],
  [0x10858, 0x10876],
  [0x10879, 0x1089E],
  [0x108A7, 0x108AF],
  [0x108E0, 0x108F2],
  [0x108F4, 0x108F5],
  [0x108FB, 0x1091B],
  [0x10920, 0x10939],
  [0x10940, 0x10959],
  [0x10980, 0x109B7],
  [0x109BC, 0x109CF],
  [0x109D2, 0x10A03],
  [0x10A05, 0x10A06],
  [0x10A0C, 0x10A13],
  [0x10A15, 0x10A17],
  [0x10A19, 0x10A35],
  [0x10A40, 0x10A48],
  [0x10A60, 0x10A7E],
  [0x10A80, 0x10A9F],
  [0x10AC0, 0x10AC7],
  [0x10AC9, 0x10AE4],
  [0x10AEB, 0x10AEF],
  [0x10B00, 0x10B35],
  [0x10B40, 0x10B55],
  [0x10B58, 0x10B72],
  [0x10B78, 0x10B91],
  [0x10BA9, 0x10BAF],
  [0x10C00, 0x10C48],
  [0x10C80, 0x10CB2],
  [0x10CC0, 0x10CF2],
  [0x10CFA, 0x10D27],
  [0x10D30, 0x10D39],
  [0x10D40, 0x10D65],
  [0x10D69, 0x10D69],
  [0x10D6F, 0x10D85],
  [0x10E60, 0x10E7E],
  [0x10E80, 0x10EA9],
  [0x10EAB, 0x10EAC],
  [0x10EB0, 0x10EB1],
  [0x10EC2, 0x10EC7],
  [0x10EFA, 0x10EFC],
  [0x10F00, 0x10F27],
  [0x10F30, 0x10F45],
  [0x10F51, 0x10F54],
  [0x10F70, 0x10F81],
  [0x10FB0, 0x10FCB],
  [0x10FE0, 0x10FF6],
  [0x11000, 0x11045],
  [0x11052, 0x1106F],
  [0x11071, 0x11075],
  [0x11080, 0x110B8],
  [0x110C2, 0x110C2],
  [0x110D0, 0x110E8],
  [0x110F0, 0x110F9],
  [0x11100, 0x11132],
  [0x11136, 0x1113F],
  [0x11144, 0x11147],
  [0x11150, 0x11172],
  [0x11176, 0x11176],
  [0x11180, 0x111BF],
  [0x111C1, 0x111C4],
  [0x111CE, 0x111DA],
  [0x111DC, 0x111DC],
  [0x111E1, 0x111F4],
  [0x11200, 0x11211],
  [0x11213, 0x11234],
  [0x11237, 0x11237],
  [0x1123E, 0x11241],
  [0x11280, 0x11286],
  [0x11288, 0x11288],
  [0x1128A, 0x1128D],
  [0x1128F, 0x1129D],
  [0x1129F, 0x112A8],
  [0x112B0, 0x112E8],
  [0x112F0, 0x112F9],
  [0x11300, 0x11303],
  [0x11305, 0x1130C],
  [0x1130F, 0x11310],
  [0x11313, 0x11328],
  [0x1132A, 0x11330],
  [0x11332, 0x11333],
  [0x11335, 0x11339],
  [0x1133D, 0x11344],
  [0x11347, 0x11348],
  [0x1134B, 0x1134C],
  [0x11350, 0x11350],
  [0x11357, 0x11357],
  [0x1135D, 0x11363],
  [0x11380, 0x11389],
  [0x1138B, 0x1138B],
  [0x1138E, 0x1138E],
  [0x11390, 0x113B5],
  [0x113B7, 0x113C0],
  [0x113C2, 0x113C2],
  [0x113C5, 0x113C5],
  [0x113C7, 0x113CA],
  [0x113CC, 0x113CD],
  [0x113D1, 0x113D1],
  [0x113D3, 0x113D3],
  [0x11400, 0x11441],
  [0x11443, 0x11445],
  [0x11447, 0x1144A],
  [0x11450, 0x11459],
  [0x1145F, 0x11461],
  [0x11480, 0x114C1],
  [0x114C4, 0x114C5],
  [0x114C7, 0x114C7],
  [0x114D0, 0x114D9],
  [0x11580, 0x115B5],
  [0x115B8, 0x115BE],
  [0x115D8, 0x115DD],
  [0x11600, 0x1163E],
  [0x11640, 0x11640],
  [0x11644, 0x11644],
  [0x11650, 0x11659],
  [0x11680, 0x116B5],
  [0x116B8, 0x116B8],
  [0x116C0, 0x116C9],
  [0x116D0, 0x116E3],
  [0x11700, 0x1171A],
  [0x1171D, 0x1172A],
  [0x11730, 0x1173B],
  [0x11740, 0x11746],
  [0x11800, 0x11838],
  [0x118A0, 0x118F2],
  [0x118FF, 0x11906],
  [0x11909, 0x11909],
  [0x1190C, 0x11913],
  [0x11915, 0x11916],
  [0x11918, 0x11935],
  [0x11937, 0x11938],
  [0x1193B, 0x1193C],
  [0x1193F, 0x11942],
  [0x11950, 0x11959],
  [0x119A0, 0x119A7],
  [0x119AA, 0x119D7],
  [0x119DA, 0x119DF],
  [0x119E1, 0x119E1],
  [0x119E3, 0x119E4],
  [0x11A00, 0x11A32],
  [0x11A35, 0x11A3E],
  [0x11A50, 0x11A97],
  [0x11A9D, 0x11A9D],
  [0x11AB0, 0x11AF8],
  [0x11B60, 0x11B67],
  [0x11BC0, 0x11BE0],
  [0x11BF0, 0x11BF9],
  [0x11C00, 0x11C08],
  [0x11C0A, 0x11C36],
  [0x11C38, 0x11C3E],
  [0x11C40, 0x11C40],
  [0x11C50, 0x11C6C],
  [0x11C72, 0x11C8F],
  [0x11C92, 0x11CA7],
  [0x11CA9, 0x11CB6],
  [0x11D00, 0x11D06],
  [0x11D08, 0x11D09],
  [0x11D0B, 0x11D36],
  [0x11D3A, 0x11D3A],
  [0x11D3C, 0x11D3D],
  [0x11D3F, 0x11D41],
  [0x11D43, 0x11D43],
  [0x11D46, 0x11D47],
  [0x11D50, 0x11D59],
  [0x11D60, 0x11D65],
  [0x11D67, 0x11D68],
  [0x11D6A, 0x11D8E],
  [0x11D90, 0x11D91],
  [0x11D93, 0x11D96],
  [0x11D98, 0x11D98],
  [0x11DA0, 0x11DA9],
  [0x11DB0, 0x11DDB],
  [0x11DE0, 0x11DE9],
  [0x11EE0, 0x11EF6],
  [0x11F00, 0x11F10],
  [0x11F12, 0x11F3A],
  [0x11F3E, 0x11F40],
  [0x11F50, 0x11F59],
  [0x11FB0, 0x11FB0],
  [0x11FC0, 0x11FD4],
  [0x12000, 0x12399],
  [0x12400, 0x1246E],
  [0x12480, 0x12543],
  [0x12F90, 0x12FF0],
  [0x13000, 0x1342F],
  [0x13441, 0x13446],
  [0x13460, 0x143FA],
  [0x14400, 0x14646],
  [0x16100, 0x1612E],
  [0x16130, 0x16139],
  [0x16800, 0x16A38],
  [0x16A40, 0x16A5E],
  [0x16A60, 0x16A69],
  [0x16A70, 0x16ABE],
  [0x16AC0, 0x16AC9],
  [0x16AD0, 0x16AED],
  [0x16B00, 0x16B2F],
  [0x16B40, 0x16B43],
  [0x16B50, 0x16B59],
  [0x16B5B, 0x16B61],
  [0x16B63, 0x16B77],
  [0x16B7D, 0x16B8F],
  [0x16D40, 0x16D6C],
  [0x16D70, 0x16D79],
  [0x16E40, 0x16E96],
  [0x16EA0, 0x16EB8],
  [0x16EBB, 0x16ED3],
  [0x16F00, 0x16F4A],
  [0x16F4F, 0x16F87],
  [0x16F8F, 0x16F9F],
  [0x16FE0, 0x16FE1],
  [0x16FE3, 0x16FE3],
  [0x16FF0, 0x16FF6],
  [0x17000, 0x18CD5],
  [0x18CFF, 0x18D1E],
  [0x18D80, 0x18DF2],
  [0x1AFF0, 0x1AFF3],
  [0x1AFF5, 0x1AFFB],
  [0x1AFFD, 0x1AFFE],
  [0x1B000, 0x1B122],
  [0x1B132, 0x1B132],
  [0x1B150, 0x1B152],
  [0x1B155, 0x1B155],
  [0x1B164, 0x1B167],
  [0x1B170, 0x1B2FB],
  [0x1BC00, 0x1BC6A],
  [0x1BC70, 0x1BC7C],
  [0x1BC80, 0x1BC88],
  [0x1BC90, 0x1BC99],
  [0x1BC9E, 0x1BC9E],
  [0x1CCF0, 0x1CCF9],
  [0x1D2C0, 0x1D2D3],
  [0x1D2E0, 0x1D2F3],
  [0x1D360, 0x1D378],
  [0x1D400, 0x1D454],
  [0x1D456, 0x1D49C],
  [0x1D49E, 0x1D49F],
  [0x1D4A2, 0x1D4A2],
  [0x1D4A5, 0x1D4A6],
  [0x1D4A9, 0x1D4AC],
  [0x1D4AE, 0x1D4B9],
  [0x1D4BB, 0x1D4BB],
  [0x1D4BD, 0x1D4C3],
  [0x1D4C5, 0x1D505],
  [0x1D507, 0x1D50A],
  [0x1D50D, 0x1D514],
  [0x1D516, 0x1D51C],
  [0x1D51E, 0x1D539],
  [0x1D53B, 0x1D53E],
  [0x1D540, 0x1D544],
  [0x1D546, 0x1D546],
  [0x1D54A, 0x1D550],
  [0x1D552, 0x1D6A5],
  [0x1D6A8, 0x1D6C0],
  [0x1D6C2, 0x1D6DA],
  [0x1D6DC, 0x1D6FA],
  [0x1D6FC, 0x1D714],
  [0x1D716, 0x1D734],
  [0x1D736, 0x1D74E],
  [0x1D750, 0x1D76E],
  [0x1D770, 0x1D788],
  [0x1D78A, 0x1D7A8],
  [0x1D7AA, 0x1D7C2],
  [0x1D7C4, 0x1D7CB],
  [0x1D7CE, 0x1D7FF],
  [0x1DF00, 0x1DF1E],
  [0x1DF25, 0x1DF2A],
  [0x1E000, 0x1E006],
  [0x1E008, 0x1E018],
  [0x1E01B, 0x1E021],
  [0x1E023, 0x1E024],
  [0x1E026, 0x1E02A],
  [0x1E030, 0x1E06D],
  [0x1E08F, 0x1E08F],
  [0x1E100, 0x1E12C],
  [0x1E137, 0x1E13D],
  [0x1E140, 0x1E149],
  [0x1E14E, 0x1E14E],
  [0x1E290, 0x1E2AD],
  [0x1E2C0, 0x1E2EB],
  [0x1E2F0, 0x1E2F9],
  [0x1E4D0, 0x1E4EB],
  [0x1E4F0, 0x1E4F9],
  [0x1E5D0, 0x1E5ED],
  [0x1E5F0, 0x1E5FA],
  [0x1E6C0, 0x1E6DE],
  [0x1E6E0, 0x1E6F5],
  [0x1E6FE, 0x1E6FF],
  [0x1E7E0, 0x1E7E6],
  [0x1E7E8, 0x1E7EB],
  [0x1E7ED, 0x1E7EE],
  [0x1E7F0, 0x1E7FE],
  [0x1E800, 0x1E8C4],
  [0x1E8C7, 0x1E8CF],
  [0x1E900, 0x1E943],
  [0x1E947, 0x1E947],
  [0x1E94B, 0x1E94B],
  [0x1E950, 0x1E959],
  [0x1EC71, 0x1ECAB],
  [0x1ECAD, 0x1ECAF],
  [0x1ECB1, 0x1ECB4],
  [0x1ED01, 0x1ED2D],
  [0x1ED2F, 0x1ED3D],
  [0x1EE00, 0x1EE03],
  [0x1EE05, 0x1EE1F],
  [0x1EE21, 0x1EE22],
  [0x1EE24, 0x1EE24],
  [0x1EE27, 0x1EE27],
  [0x1EE29, 0x1EE32],
  [0x1EE34, 0x1EE37],
  [0x1EE39, 0x1EE39],
  [0x1EE3B, 0x1EE3B],
  [0x1EE42, 0x1EE42],
  [0x1EE47, 0x1EE47],
  [0x1EE49, 0x1EE49],
  [0x1EE4B, 0x1EE4B],
  [0x1EE4D, 0x1EE4F],
  [0x1EE51, 0x1EE52],
  [0x1EE54, 0x1EE54],
  [0x1EE57, 0x1EE57],
  [0x1EE59, 0x1EE59],
  [0x1EE5B, 0x1EE5B],
  [0x1EE5D, 0x1EE5D],
  [0x1EE5F, 0x1EE5F],
  [0x1EE61, 0x1EE62],
  [0x1EE64, 0x1EE64],
  [0x1EE67, 0x1EE6A],
  [0x1EE6C, 0x1EE72],
  [0x1EE74, 0x1EE77],
  [0x1EE79, 0x1EE7C],
  [0x1EE7E, 0x1EE7E],
  [0x1EE80, 0x1EE89],
  [0x1EE8B, 0x1EE9B],
  [0x1EEA1, 0x1EEA3],
  [0x1EEA5, 0x1EEA9],
  [0x1EEAB, 0x1EEBB],
  [0x1F100, 0x1F10C],
  [0x1F130, 0x1F149],
  [0x1F150, 0x1F169],
  [0x1F170, 0x1F189],
  [0x1FBF0, 0x1FBF9],
  [0x20000, 0x2A6DF],
  [0x2A700, 0x2B81D],
  [0x2B820, 0x2CEAD],
  [0x2CEB0, 0x2EBE0],
  [0x2EBF0, 0x2EE5D],
  [0x2F800, 0x2FA1D],
  [0x30000, 0x3134A],
  [0x31350, 0x33479],
];
// ranges: 844

/// What the entry points that cannot return an error return for a
/// source they refused to lex: one synthetic refusal token plus `Eof`.
/// Both sit at line 1, column 1.
List<Token> budgetRefusalTokens(RubyLexError error) {
  return [
    Token(
        type: TokenType.name,
        value: error.toString(),
        line: 1,
        column: 1,
        typeName: budgetRefusalTypeName,
        flags: TOKEN_SYNTHETIC),
    const Token(type: TokenType.eof, value: '', line: 1, column: 1),
  ];
}

/// Tokenize Ruby source (Phase-1 = Ruby 1.8 lexer). Returns the
/// EOF-terminated token list. Diagnostics are dropped silently.
List<Token> tokenizeRuby(String source) {
  return tokenizeRubyDiag(source).$1;
}

/// Tokenize against a specific Ruby era. Returns a typed
/// [RubyLexBudget] for an over-long source instead of failing closed.
List<Token> tokenizeRubyForVersion(String source, String version) {
  final byteLen = utf8.encode(source).length;
  if (byteLen > maxSourceBytes) {
    throw RubyLexBudget(
        which: 'source bytes', limit: maxSourceBytes, actual: byteLen);
  }
  final RubyLexer lexer;
  try {
    lexer = RubyLexer(version);
  } on String catch (s) {
    throw RubyLexFailure(s);
  }
  lexer.push(source);
  try {
    lexer.finish();
    // coverage:ignore-start
    // PROOF: unreachable — `finish` throws only via the engine error
    // channel, which the fixed TOML never exercises (see `push`).
  } on String catch (s) {
    throw RubyLexFailure(s);
    // coverage:ignore-end
  }
  return lexer.drainTokens();
}

/// Tokenize with a custom [ParserOracle].
List<Token> tokenizeRubyWithOracle(String source, ParserOracle oracle) {
  final RubyLexer lexer;
  try {
    lexer = RubyLexer.withOracle('1.8', oracle);
    // coverage:ignore-start
    // PROOF: unreachable — the 1.8 definition always builds (pinned
    // by the machine tests).
  } on String catch (e) {
    throw StateError('ruby 1.8 lexer definition: "$e"');
    // coverage:ignore-end
  }
  try {
    lexer.push(source);
  } on RubyLexError catch (e) {
    if (e is RubyLexBudget) {
      return budgetRefusalTokens(e);
      // coverage:ignore-start
      // PROOF: unreachable — `push` throws only budgets publicly; the
      // Lex channel needs an engine failure (see `push`).
    } else {
      return lexer.drainTokens();
      // coverage:ignore-end
    }
  }
  try {
    lexer.finish();
    // coverage:ignore-start
    // PROOF: unreachable — `finish` throws only via the engine error
    // channel (see `push`).
  } on String {
    return lexer.drainTokens();
    // coverage:ignore-end
  }
  return lexer.drainTokens();
}

/// Same as [tokenizeRuby] but also returns recorded diagnostics.
(List<Token>, List<Diagnostic>) tokenizeRubyDiag(String source) {
  final RubyLexer lexer;
  try {
    lexer = RubyLexer('1.8');
    // coverage:ignore-start
    // PROOF: unreachable — the 1.8 definition always builds (pinned
    // by the machine tests).
  } on String catch (e) {
    throw StateError('ruby 1.8 lexer definition: "$e"');
    // coverage:ignore-end
  }
  try {
    lexer.push(source);
  } on RubyLexError catch (e) {
    final diags = List<Diagnostic>.of(lexer._diagnostics)
      ..add(Diagnostic(
          code: 'lex-error:$e', line: lexer._line, column: lexer._column));
    if (e is RubyLexBudget) {
      return (budgetRefusalTokens(e), diags);
      // coverage:ignore-start
      // PROOF: unreachable — `push` throws only budgets publicly (see
      // `push`).
    } else {
      return (lexer.drainTokens(), diags);
      // coverage:ignore-end
    }
  }
  try {
    lexer.finish();
    // coverage:ignore-start
    // PROOF: unreachable — `finish` throws only via the engine error
    // channel (see `push`).
  } on String catch (e) {
    final diags = List<Diagnostic>.of(lexer._diagnostics)
      ..add(Diagnostic(
          code: 'finish-error:$e', line: lexer._line, column: lexer._column));
    return (lexer.drainTokens(), diags);
    // coverage:ignore-end
  }
  return (
    lexer.drainTokens(),
    List<Diagnostic>.of(lexer._diagnostics),
  );
}
