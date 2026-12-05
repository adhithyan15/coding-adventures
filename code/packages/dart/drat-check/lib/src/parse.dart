/// The kernel's private reader: strict DIMACS CNF and DRAT text.
///
/// It shares nothing with any solver reader on purpose: a parser bug
/// must not be able to fool both sides alike.
library;

// ─── Literals ─────────────────────────────────────────────────────────────
//
// A literal is an int code, `2·var + sign`, with `sign = 1` for a
// negated literal and `var` 0-based. DIMACS `3` is code 4, `-3` is 5.

/// The negation of a literal code.
int negLit(int lit) => lit ^ 1;

/// The 0-based variable of a literal code.
int litVar(int lit) => lit >> 1;

/// Literal code → DIMACS integer, for messages.
int litToDimacs(int lit) {
  final magnitude = litVar(lit) + 1;
  return lit & 1 == 1 ? -magnitude : magnitude;
}

/// The largest variable limit the literal encoding can hold.
const int maxVarLimit = 1 << 30;

// ─── Whitespace (exact Rust `char::is_whitespace` set) ─────────────────────

/// Whether [rune] is Rust `White_Space` (what `trim` and
/// `split_whitespace` use). Dart's trim/`\s` differ on NEL/NBSP.
///
/// (Duplicated from sibling lanes to keep this crate dep-free like
/// the reference.)
bool _isRustWhitespace(int rune) {
  if (rune == 0x09 ||
      rune == 0x0A ||
      rune == 0x0B ||
      rune == 0x0C ||
      rune == 0x0D ||
      rune == 0x20 ||
      rune == 0x85 ||
      rune == 0xA0 ||
      rune == 0x1680 ||
      rune == 0x2028 ||
      rune == 0x2029 ||
      rune == 0x202F ||
      rune == 0x205F ||
      rune == 0x3000) {
    return true;
  }
  return rune >= 0x2000 && rune <= 0x200A;
}

/// Trims Rust whitespace from both ends, like `str::trim`.
String _rustTrim(String s) {
  final runes = s.runes.toList();
  var start = 0;
  var end = runes.length;
  while (start < end && _isRustWhitespace(runes[start])) {
    start++;
  }
  while (end > start && _isRustWhitespace(runes[end - 1])) {
    end--;
  }
  return String.fromCharCodes(runes.sublist(start, end));
}

/// Splits on Rust-whitespace runs, like `str::split_whitespace`.
List<String> _splitWhitespace(String s) {
  final runes = s.runes.toList();
  final parts = <String>[];
  var i = 0;
  while (i < runes.length) {
    while (i < runes.length && _isRustWhitespace(runes[i])) {
      i++;
    }
    if (i >= runes.length) break;
    final start = i;
    while (i < runes.length && !_isRustWhitespace(runes[i])) {
      i++;
    }
    parts.add(String.fromCharCodes(runes.sublist(start, i)));
  }
  return parts;
}

/// Splits into lines like Rust `str::lines` (on `\n`, one trailing
/// `\r` stripped per line).
List<String> _lines(String text) {
  final raw = text.split('\n');
  // A trailing newline yields no extra line (the empty tail filters
  // out below, same as the reference).
  return [
    for (final line in raw)
      line.endsWith('\r') ? line.substring(0, line.length - 1) : line,
  ];
}

// ─── Integers ───────────────────────────────────────────────────────────────

/// `0` or a digit string with no leading zero.
bool _isCanonicalDigits(String digits) {
  if (digits.isEmpty) return false;
  for (final unit in digits.codeUnits) {
    if (unit < 0x30 || unit > 0x39) return false;
  }
  return digits == '0' || !digits.startsWith('0');
}

/// The strict VER11 integer grammar as an `int`, or null:
/// `-?(0|[1-9][0-9]*)` in int64 range, where `-0` is **not** an
/// integer and `+` is rejected (unlike `int.tryParse`).
int? _parseInt(String token) {
  final digits = token.startsWith('-') ? token.substring(1) : token;
  if (!_isCanonicalDigits(digits)) {
    return null;
  }
  // The vetted shape ([-]digits, no spaces/signs/underscores) makes
  // tryParse exact: it only fails on int64 overflow, like Rust.
  final value = int.tryParse(token);
  if (value == null) {
    return null;
  }
  if (token.startsWith('-') && value == 0) {
    return null; // `-0`
  }
  return value;
}

/// A non-negative header count: canonical digits, full u64 range.
///
/// Returned as [BigInt]: values past int64 are representable to the
/// reference (`usize`) and must compare (not fail) against the limit.
BigInt? _parseCount(String token) {
  if (!_isCanonicalDigits(token)) {
    return null;
  }
  // Vetted digits always parse (arbitrary precision).
  final value = BigInt.parse(token);
  if (value > _maxU64) {
    return null; // past u64, like the reference
  }
  return value;
}

final BigInt _maxU64 = BigInt.parse('18446744073709551615');

/// DIMACS integer → literal code. The caller has checked `value != 0`
/// and `|value| <= limit`, so `.abs()` is exact.
int _litFromDimacs(int value) {
  final v = value.abs() - 1;
  return (v << 1) | (value < 0 ? 1 : 0);
}

// ─── Formula and steps ──────────────────────────────────────────────────────

/// A parsed formula.
class Formula {
  /// A formula with [numVars] variables and [clauses] as written.
  Formula({required this.numVars, required List<List<int>> clauses})
      : clauses = [for (final c in clauses) List<int>.of(c)];

  /// Declared variable count.
  final int numVars;

  /// Clauses, as written.
  final List<List<int>> clauses;

  @override
  bool operator ==(Object other) =>
      other is Formula &&
      other.numVars == numVars &&
      _clausesEqual(other.clauses, clauses);

  @override
  int get hashCode =>
      Object.hash(numVars, Object.hashAll(clauses.map(Object.hashAll)));
}

/// Whether a proof step adds or deletes its clause.
enum StepKind {
  /// Add a lemma; it must be RUP or RAT.
  add,

  /// Delete a clause; it must be present.
  delete,
}

/// One proof step.
class Step {
  /// A step of [kind] with [lits] ending on [line] (1-based).
  Step({required this.kind, required List<int> lits, required this.line})
      : lits = List<int>.of(lits);

  /// Add or delete.
  final StepKind kind;

  /// The clause, literals in the order written (RAT uses the first).
  final List<int> lits;

  /// 1-based line on which the step ends.
  final int line;

  @override
  bool operator ==(Object other) =>
      other is Step &&
      other.kind == kind &&
      _litsEqual(other.lits, lits) &&
      other.line == line;

  @override
  int get hashCode => Object.hash(kind, Object.hashAll(lits), line);
}

bool _litsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _clausesEqual(List<List<int>> a, List<List<int>> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (!_litsEqual(a[i], b[i])) return false;
  }
  return true;
}

// ─── Parse errors ─────────────────────────────────────────────────────────────

/// Why an input could not be read.
sealed class ParseError implements Exception {
  const ParseError();
}

/// The formula is not strict DIMACS CNF.
final class FormulaError extends ParseError {
  const FormulaError({required this.line, required this.message});

  /// 1-based line.
  final int line;

  /// What is wrong.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is FormulaError && other.line == line && other.message == message;

  @override
  int get hashCode => Object.hash(line, message);

  @override
  String toString() => 'formula line $line: $message';
}

/// A proof token is not an integer or a well-placed `d`.
final class BadProofTokenError extends ParseError {
  const BadProofTokenError({required this.line, required this.token});

  /// 1-based line.
  final int line;

  /// The token.
  final String token;

  @override
  bool operator ==(Object other) =>
      other is BadProofTokenError && other.line == line && other.token == token;

  @override
  int get hashCode => Object.hash(line, token);

  @override
  String toString() => 'proof line $line: unexpected token `$token`';
}

/// The proof ends inside a step.
final class TruncatedError extends ParseError {
  const TruncatedError({required this.line});

  /// The last line.
  final int line;

  @override
  bool operator ==(Object other) =>
      other is TruncatedError && other.line == line;

  @override
  int get hashCode => line.hashCode;

  @override
  String toString() => 'proof line $line: proof ends inside a step (truncated)';
}

/// A proof literal's variable is above the limit.
final class ProofVarOverLimitError extends ParseError {
  const ProofVarOverLimitError(
      {required this.line, required this.literal, required this.limit});

  /// 1-based line.
  final int line;

  /// The literal as written.
  final int literal;

  /// The limit.
  final int limit;

  @override
  bool operator ==(Object other) =>
      other is ProofVarOverLimitError &&
      other.line == line &&
      other.literal == literal &&
      other.limit == limit;

  @override
  int get hashCode => Object.hash(line, literal, limit);

  @override
  String toString() =>
      'proof line $line: literal $literal exceeds the variable limit $limit';
}

// ─── Readers ──────────────────────────────────────────────────────────────────

/// Lines that carry content: not blank, not a comment. Yields
/// `(1-based line number, trimmed text)` and stops at a `%` line when
/// [percentEnds] is set.
List<(int, String)> _contentLines(String text, bool percentEnds) {
  final result = <(int, String)>[];
  final lines = _lines(text);
  for (var i = 0; i < lines.length; i++) {
    final trimmed = _rustTrim(lines[i]);
    if (percentEnds && trimmed == '%') {
      break;
    }
    if (trimmed.isEmpty || trimmed.startsWith('c')) {
      continue;
    }
    result.add((i + 1, trimmed));
  }
  return result;
}

/// Reads a strict DIMACS CNF formula with at most [maxVars] variables.
///
/// Throws [FormulaError] on any violation.
Formula parseFormula(String text, int maxVars) {
  int? headerVars;
  // Kept wide: a header may declare more clauses than fit in an int,
  // and the mismatch message must print the declared count exactly.
  BigInt? headerClauses;
  final clauses = <List<int>>[];
  var current = <int>[];
  var last = 1;
  for (final entry in _contentLines(text, true)) {
    final line = entry.$1;
    final content = entry.$2;
    last = line;
    if (content.startsWith('p')) {
      if (headerVars != null) {
        throw FormulaError(line: line, message: 'second `p` header');
      }
      final parts = _splitWhitespace(content);
      BigInt? v;
      BigInt? c;
      if (parts.length == 4 && parts[0] == 'p' && parts[1] == 'cnf') {
        v = _parseCount(parts[2]);
        c = v == null ? null : _parseCount(parts[3]);
      }
      if (v == null || c == null) {
        throw FormulaError(line: line, message: 'malformed header `$content`');
      }
      if (v > BigInt.from(maxVars)) {
        throw FormulaError(
            line: line, message: '$v variables exceeds the limit $maxVars');
      }
      headerVars = v.toInt();
      headerClauses = c;
      continue;
    }
    final numVars = headerVars;
    if (numVars == null) {
      throw FormulaError(
          line: line, message: 'clause before the `p cnf` header');
    }
    for (final token in _splitWhitespace(content)) {
      final value = _parseInt(token);
      if (value == null) {
        throw FormulaError(line: line, message: '`$token` is not an integer');
      }
      if (value == 0) {
        clauses.add(current);
        current = [];
      } else if (BigInt.from(value).abs() > BigInt.from(numVars)) {
        throw FormulaError(
            line: line,
            message: 'literal $value is outside $numVars variables');
      } else {
        current.add(_litFromDimacs(value));
      }
    }
  }
  final numVars = headerVars;
  final declared = headerClauses;
  if (numVars == null || declared == null) {
    throw FormulaError(line: last, message: 'no `p cnf` header');
  }
  if (current.isNotEmpty) {
    throw FormulaError(line: last, message: 'last clause has no terminating 0');
  }
  if (BigInt.from(clauses.length) != declared) {
    throw FormulaError(
        line: last,
        message: 'header declares $declared clauses, found ${clauses.length}');
  }
  return Formula(numVars: numVars, clauses: clauses);
}

/// Reads a DRAT text proof whose literals stay within [maxVars].
///
/// Throws [ParseError] on any violation.
List<Step> parseProof(String text, int maxVars) {
  final steps = <Step>[];
  var lits = <int>[];
  var deleting = false;
  var last = 1;
  for (final entry in _contentLines(text, false)) {
    final line = entry.$1;
    final content = entry.$2;
    last = line;
    for (final token in _splitWhitespace(content)) {
      if (token == 'd' && lits.isEmpty && !deleting) {
        deleting = true;
        continue;
      }
      final value = _parseInt(token);
      if (value == null) {
        throw BadProofTokenError(line: line, token: token);
      }
      if (value == 0) {
        final kind = deleting ? StepKind.delete : StepKind.add;
        steps.add(Step(kind: kind, lits: lits, line: line));
        lits = [];
        deleting = false;
      } else if (BigInt.from(value).abs() > BigInt.from(maxVars)) {
        throw ProofVarOverLimitError(
            line: line, literal: value, limit: maxVars);
      } else {
        lits.add(_litFromDimacs(value));
      }
    }
  }
  if (deleting || lits.isNotEmpty) {
    throw TruncatedError(line: last);
  }
  return steps;
}
