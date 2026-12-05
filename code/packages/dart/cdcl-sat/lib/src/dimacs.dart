/// DIMACS CNF: the lingua franca of SAT solvers.
///
/// A strict reader (anything doubtful is an error with a line
/// number) and a writer. Strictness matters: a reader that silently
/// "fixes" a malformed file proves a property of a formula nobody
/// wrote.
library;

import 'lit.dart';

/// The default cap on a header's variable count: 2^20.
///
/// A solver loaded from a formula spends roughly 100 bytes per
/// declared variable, so at 2^20 a hostile header costs about
/// 100 MB. Callers that need bigger formulas raise the limit with
/// [parseDimacsWithLimit].
const int defaultMaxVars = 1 << 20;

/// The largest limit [parseDimacsWithLimit] honours: the literal
/// encoding packs `2·var + 1` into a u32, so variables stop at 2^31.
const int maxVarsLimit = 1 << 31;

/// A formula in conjunctive normal form: an AND of clauses, each an
/// OR of literals over variables `0..numVars`.
class Cnf {
  Cnf({this.numVars = 0, List<List<Lit>>? clauses}) : clauses = clauses ?? [];

  /// Number of variables. Every literal's variable index is below
  /// this.
  int numVars;

  /// The clauses, in order.
  List<List<Lit>> clauses;

  /// An empty formula (trivially satisfiable) over [numVars]
  /// variables. (The reference's `Cnf::new`; `new` cannot be a
  /// Dart constructor name beside the default one.)
  factory Cnf.empty(int numVars) => Cnf(numVars: numVars);

  /// Appends a clause, growing [numVars] if the clause mentions a
  /// new variable.
  void addClause(List<Lit> clause) {
    var max = -1;
    for (final l in clause) {
      final i = l.variable.index;
      if (i > max) max = i;
    }
    if (max >= 0 && max + 1 > numVars) {
      numVars = max + 1;
    }
    clauses.add(List<Lit>.of(clause));
  }

  /// Whether [assignment] (one value per variable) makes every
  /// clause true.
  ///
  /// This is the check every SAT answer is re-verified with: it
  /// shares no code with the solver. A missing variable counts its
  /// literals as unsatisfied.
  bool isSatisfiedBy(List<bool> assignment) {
    for (final c in clauses) {
      var sat = false;
      for (final l in c) {
        final i = l.variable.index;
        if (i < assignment.length && assignment[i] != l.isNegated()) {
          sat = true;
          break;
        }
      }
      if (!sat) return false;
    }
    return true;
  }

  @override
  bool operator ==(Object other) =>
      other is Cnf &&
      other.numVars == numVars &&
      _clausesEqual(other.clauses, clauses);

  @override
  int get hashCode =>
      Object.hash(numVars, Object.hashAll(clauses.map(Object.hashAll)));
}

bool _clausesEqual(List<List<Lit>> a, List<List<Lit>> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    final ca = a[i], cb = b[i];
    if (ca.length != cb.length) return false;
    for (var j = 0; j < ca.length; j++) {
      if (ca[j] != cb[j]) return false;
    }
  }
  return true;
}

// ─── Errors ────────────────────────────────────────────────────────────────

/// What went wrong while reading DIMACS text.
sealed class DimacsErrorKind {
  const DimacsErrorKind();
}

/// A clause appeared before the `p cnf` header.
final class MissingHeader extends DimacsErrorKind {
  const MissingHeader();

  @override
  bool operator ==(Object other) => other is MissingHeader;

  @override
  int get hashCode => 0x1bad;
}

/// A second `p` line.
final class DuplicateHeader extends DimacsErrorKind {
  const DuplicateHeader();

  @override
  bool operator ==(Object other) => other is DuplicateHeader;

  @override
  int get hashCode => 0x2bad;
}

/// The `p` line is not `p cnf <vars> <clauses>`.
final class BadHeader extends DimacsErrorKind {
  const BadHeader(this.why);

  final String why;

  @override
  bool operator ==(Object other) => other is BadHeader && other.why == why;

  @override
  int get hashCode => why.hashCode;
}

/// The header's variable count is above the caller's limit.
final class TooManyVars extends DimacsErrorKind {
  const TooManyVars({required this.declared, required this.limit});

  /// Declared count (wide: a header may declare past int64, and the
  /// message must print it exactly).
  final BigInt declared;

  /// The caller's limit.
  final int limit;

  @override
  bool operator ==(Object other) =>
      other is TooManyVars &&
      other.declared == declared &&
      other.limit == limit;

  @override
  int get hashCode => Object.hash(declared, limit);
}

/// A token is not an integer.
final class BadLiteral extends DimacsErrorKind {
  const BadLiteral(this.token);

  final String token;

  @override
  bool operator ==(Object other) => other is BadLiteral && other.token == token;

  @override
  int get hashCode => token.hashCode;
}

/// A literal's variable is above the declared variable count.
final class VarOutOfRange extends DimacsErrorKind {
  const VarOutOfRange({required this.literal, required this.numVars});

  /// The literal as written.
  final int literal;

  /// The declared variable count.
  final int numVars;

  @override
  bool operator ==(Object other) =>
      other is VarOutOfRange &&
      other.literal == literal &&
      other.numVars == numVars;

  @override
  int get hashCode => Object.hash(literal, numVars);
}

/// The input ended inside a clause (no terminating `0`).
final class UnterminatedClause extends DimacsErrorKind {
  const UnterminatedClause();

  @override
  bool operator ==(Object other) => other is UnterminatedClause;

  @override
  int get hashCode => 0x7bad;
}

/// The number of clauses differs from the header.
final class ClauseCountMismatch extends DimacsErrorKind {
  const ClauseCountMismatch({required this.declared, required this.found});

  /// Header count (wide: see [TooManyVars.declared]).
  final BigInt declared;

  /// Clauses actually read.
  final int found;

  @override
  bool operator ==(Object other) =>
      other is ClauseCountMismatch &&
      other.declared == declared &&
      other.found == found;

  @override
  int get hashCode => Object.hash(declared, found);
}

/// A DIMACS reading error, with the 1-based line it was found on.
final class DimacsError implements Exception {
  const DimacsError({required this.line, required this.kind});

  /// 1-based line number (the last line, for end-of-input errors).
  final int line;

  /// What went wrong.
  final DimacsErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is DimacsError && other.line == line && other.kind == kind;

  @override
  int get hashCode => Object.hash(line, kind);

  @override
  String toString() {
    final what = switch (kind) {
      MissingHeader() => 'clause before the `p cnf` header',
      DuplicateHeader() => 'second `p` header',
      BadHeader(:final why) => 'malformed header: $why',
      TooManyVars(:final declared, :final limit) =>
        'header declares $declared variables; the limit is $limit',
      BadLiteral(:final token) => '`$token` is not an integer literal',
      VarOutOfRange(:final literal, :final numVars) =>
        'literal $literal is outside the declared $numVars variables',
      UnterminatedClause() => 'last clause has no terminating 0',
      ClauseCountMismatch(:final declared, :final found) =>
        'header declares $declared clauses but $found were found',
    };
    return 'DIMACS line $line: $what';
  }
}

// ─── Whitespace (exact Rust `char::is_whitespace` set) ──────────────────────

/// Whether [rune] is Rust `White_Space` (what `trim` and
/// `split_whitespace` use). Dart's trim/`\s` differ on NEL/NBSP.
///
/// (Duplicated from the sibling drat-check lane to keep this crate
/// dep-free like the reference.)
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

/// Splits into lines like Rust `str::lines`: on `\n`, one
/// trailing `\r` stripped per line, and no phantom line after a
/// final newline (line numbers after it would be wrong).
List<String> _lines(String text) {
  if (text.isEmpty) {
    return [];
  }
  final raw = text.split('\n');
  if (text.endsWith('\n')) {
    raw.removeLast();
  }
  return [
    for (final line in raw)
      line.endsWith('\r') ? line.substring(0, line.length - 1) : line,
  ];
}

// ─── Reader ──────────────────────────────────────────────────────────────────

/// `0`, or ASCII digits with no leading zero.
bool _canonicalDigits(String s) {
  if (s.isEmpty) return false;
  for (final unit in s.codeUnits) {
    if (unit < 0x30 || unit > 0x39) return false;
  }
  return s == '0' || !s.startsWith('0');
}

/// The strict integer grammar shared with `drat-check`:
/// `-?(0|[1-9][0-9]*)` in int64 range, with `-0` not an integer.
int? _strictInt(String token) {
  final digits = token.startsWith('-') ? token.substring(1) : token;
  if (!_canonicalDigits(digits)) {
    return null;
  }
  // The vetted shape makes tryParse exact: it only fails on int64
  // overflow, like the reference.
  final value = int.tryParse(token);
  if (value == null) {
    return null;
  }
  if (token.startsWith('-') && value == 0) {
    return null; // `-0`
  }
  return value;
}

final BigInt _maxU64 = BigInt.parse('18446744073709551615');

/// A header count: canonical digits in u64 range (the reference's
/// `usize`), kept wide so limit checks and messages stay exact.
BigInt? _parseCount(String token) {
  if (!_canonicalDigits(token)) {
    return null;
  }
  final value = BigInt.parse(token);
  if (value > _maxU64) {
    return null;
  }
  return value;
}

/// Parses `p cnf <vars> <clauses>`, rejecting variable counts above
/// [maxVars].
(int, BigInt) _parseHeader(String line, int maxVars) {
  final fields = _splitWhitespace(line);
  if (fields.length != 4 || fields[0] != 'p' || fields[1] != 'cnf') {
    throw DimacsError(
        line: -1,
        kind: BadHeader('expected `p cnf <vars> <clauses>`, got `$line`'));
  }
  BigInt number(String s, String what) {
    final v = _parseCount(s);
    if (v == null) {
      throw DimacsError(
          line: -1,
          kind: BadHeader('$what `$s` is not a non-negative integer'));
    }
    return v;
  }

  final vars = number(fields[2], 'variable count');
  final clauses = number(fields[3], 'clause count');
  if (vars > BigInt.from(maxVars)) {
    throw DimacsError(
        line: -1, kind: TooManyVars(declared: vars, limit: maxVars));
  }
  return (vars.toInt(), clauses);
}

/// Reads DIMACS CNF text with the default variable limit.
///
/// Throws [DimacsError] on any violation.
Cnf parseDimacs(String text) => parseDimacsWithLimit(text, defaultMaxVars);

/// Reads DIMACS CNF text, rejecting headers that declare more than
/// [maxVars] variables. Limits above [maxVarsLimit] are lowered to
/// it.
///
/// Throws [DimacsError] on any violation.
Cnf parseDimacsWithLimit(String text, int maxVars) {
  maxVars = maxVars < maxVarsLimit ? maxVars : maxVarsLimit;
  int? headerVars;
  BigInt? headerClauses;
  final clauses = <List<Lit>>[];
  var current = <Lit>[];
  var lastLine = 0;

  final lines = _lines(text);
  for (var index = 0; index < lines.length; index++) {
    final lineNo = index + 1;
    lastLine = lineNo;
    final line = _rustTrim(lines[index]);
    if (line.isEmpty || line.startsWith('c')) {
      continue;
    }
    if (line == '%') {
      break;
    }
    if (line.startsWith('p')) {
      if (headerVars != null) {
        throw DimacsError(line: lineNo, kind: const DuplicateHeader());
      }
      try {
        final h = _parseHeader(line, maxVars);
        headerVars = h.$1;
        headerClauses = h.$2;
      } on DimacsError catch (e) {
        throw DimacsError(line: lineNo, kind: e.kind);
      }
      continue;
    }
    final numVars = headerVars;
    if (numVars == null) {
      throw DimacsError(line: lineNo, kind: const MissingHeader());
    }
    for (final token in _splitWhitespace(line)) {
      final value = _strictInt(token);
      if (value == null) {
        throw DimacsError(line: lineNo, kind: BadLiteral(token));
      }
      if (value == 0) {
        clauses.add(current);
        current = [];
        continue;
      }
      if (BigInt.from(value).abs() > BigInt.from(numVars)) {
        throw DimacsError(
            line: lineNo,
            kind: VarOutOfRange(literal: value, numVars: numVars));
      }
      // In range and non-zero, so the conversion cannot fail.
      current.add(Lit.fromDimacs(value)!);
    }
  }

  final numVars = headerVars;
  final declared = headerClauses;
  if (numVars == null || declared == null) {
    throw DimacsError(
        line: lastLine > 1 ? lastLine : 1, kind: const MissingHeader());
  }
  if (current.isNotEmpty) {
    throw DimacsError(line: lastLine, kind: const UnterminatedClause());
  }
  if (BigInt.from(clauses.length) != declared) {
    throw DimacsError(
        line: lastLine > 1 ? lastLine : 1,
        kind: ClauseCountMismatch(declared: declared, found: clauses.length));
  }
  return Cnf(numVars: numVars, clauses: clauses);
}

/// Writes a formula as DIMACS CNF text: a header, then one clause
/// per line.
String writeDimacs(Cnf cnf) {
  final out = StringBuffer('p cnf ${cnf.numVars} ${cnf.clauses.length}\n');
  for (final clause in cnf.clauses) {
    for (final lit in clause) {
      out.write('$lit ');
    }
    out.write('0\n');
  }
  return out.toString();
}
