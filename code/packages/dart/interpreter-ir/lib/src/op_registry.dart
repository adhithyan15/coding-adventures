/// The **standard operation registry** — one list naming every
/// operation a frontend may emit and every backend must lower or refuse.
///
/// The Dart lane of the reference `op_registry` module.
library;

import 'debug_escape.dart';
import 'exception_kind.dart';
import 'instr.dart';

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// How an operation appears in IIR.
enum OpKind {
  /// An instruction mnemonic: `instr.op == name`.
  op,

  /// A standard `call_builtin` name.
  builtin,
}

/// The family an operation belongs to. Purely descriptive.
enum OpFamily {
  /// Integer (and, for the classic ops, `f64`) arithmetic.
  arithmetic,

  /// Comparisons producing a 0/1 or `bool` result.
  comparison,

  /// `f64` math functions.
  float,

  /// Integer↔real conversions.
  conversion,

  /// Writes to the program's single ordered output stream.
  output,

  /// Byte strings.
  string,

  /// Program-terminating error operations.
  error,

  /// The dynamic-value representation — one tagged machine word.
  dynamic,
}

/// What a backend does with one registry operation.
sealed class OpSupport {
  const OpSupport();

  /// `true` for [Lowered].
  bool isLowered() => this is Lowered;
}

/// The backend lowers this operation to instructions it supports.
final class Lowered extends OpSupport {
  const Lowered();

  @override
  bool operator ==(Object other) => other is Lowered;

  @override
  int get hashCode => 0x10ad;
}

/// The backend cannot lower this operation; the string says why.
final class Refused extends OpSupport {
  const Refused(this.reason);

  final String reason;

  @override
  bool operator ==(Object other) => other is Refused && other.reason == reason;

  @override
  int get hashCode => reason.hashCode;
}

/// The reason every backend gives for the four PR1b operations until
/// PR1b lowers them.
const String notYetLoweredPr1b = 'not yet lowered; LANG83 PR1b';

/// Why a backend without the tagged-word runtime refuses the PR7f
/// dynamic-value primitives.
const String noTaggedWordRuntime =
    'this backend holds dynamic values structurally and '
    'does not link the tagged-word runtime the dyn_* primitives call (LANG83 PR7f)';

/// Why the tagged-word backends refuse `dyn_symbol`.
const String symbolsAreInternedConstants =
    'symbols reach this backend as interned '
    '`const name : symbol` immediates; a dyn_symbol call is not lowered (LANG83 PR7f)';

/// The `introducedBy` tag of the four operations PR1b will lower.
const String lang83pr1b = 'LANG83 PR1b';

/// The `introducedBy` tag of the overflow-checked arithmetic family.
const String lang83pr4 = 'LANG83 PR4';

/// The `introducedBy` tag of the non-trapping IEEE-754 `f64` family.
const String lang83pr6c = 'LANG83 PR6c';

/// The `introducedBy` tag of the language-neutral float primitives.
const String lang83pr7b = 'LANG83 PR7b';

/// The `introducedBy` tag of the dynamic-value primitives.
const String lang83pr7f = 'LANG83 PR7f';

/// One registered operation.
class OpSpec {
  const OpSpec({
    required this.name,
    required this.kind,
    required this.family,
    required this.arity,
    required this.dest,
    required this.operandTypes,
    required this.mayTrap,
    this.terminator = false,
    required this.introducedBy,
  });

  /// The operation's name.
  final String name;

  /// Op or Builtin.
  final OpKind kind;

  /// Descriptive family.
  final OpFamily family;

  /// Number of value operands.
  final int arity;

  /// Whether the operation writes a `dest`.
  final bool dest;

  /// One descriptive type per operand.
  final List<String> operandTypes;

  /// The trap kinds this operation may raise.
  final List<String> mayTrap;

  /// `true` if control never falls through this operation.
  final bool terminator;

  /// The spec slice that defined the operation.
  final String introducedBy;

  /// `true` if this entry is one of the operations PR1b will lower.
  bool isPr1b() => introducedBy == lang83pr1b;

  /// `true` if this entry is one of the PR4 overflow-checked ops.
  bool isPr4() => introducedBy == lang83pr4;

  /// `true` if this entry is one of the PR6c IEEE `f64` ops.
  bool isPr6c() => introducedBy == lang83pr6c;

  /// `true` if this entry is one of the PR7b neutral float primitives.
  bool isPr7b() => introducedBy == lang83pr7b;

  /// `true` if this entry is one of the PR7f dynamic-value primitives.
  bool isPr7f() => introducedBy == lang83pr7f;

  @override
  bool operator ==(Object other) =>
      other is OpSpec &&
      other.name == name &&
      other.kind == kind &&
      other.family == family &&
      other.arity == arity &&
      other.dest == dest &&
      _stringListsEqual(other.operandTypes, operandTypes) &&
      _stringListsEqual(other.mayTrap, mayTrap) &&
      other.terminator == terminator &&
      other.introducedBy == introducedBy;

  @override
  int get hashCode => Object.hash(
    name,
    kind,
    family,
    arity,
    dest,
    Object.hashAll(operandTypes),
    Object.hashAll(mayTrap),
    terminator,
    introducedBy,
  );
}

bool _stringListsEqual(List<String> a, List<String> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

// Shared operand-type and trap lists (all const, shared by reference).
const List<String> _noTrap = [];
const List<String> _divZeroOnly = [trapDivZero];
const List<String> _boundsOnly = [trapBounds];
const List<String> _convRangeOnly = [trapConvRange];
const List<String> _divZeroOrOverflow = [trapDivZero, trapOverflow];
const List<String> _overflowOnly = [trapOverflow];
const List<String> _anyRegisteredKind = [catchAny];

const List<String> _binNum = ['num', 'num'];
const List<String> _unNum = ['num'];
const List<String> _unF64 = ['f64'];
const List<String> _binF64 = ['f64', 'f64'];
const List<String> _binI64 = ['i64', 'i64'];
const List<String> _unI64 = ['i64'];
const List<String> _unDyn = ['dyn'];

OpSpec _spec(
  String name,
  OpKind kind,
  OpFamily family,
  int arity,
  bool dest,
  List<String> operandTypes,
  List<String> mayTrap,
  String introducedBy,
) => OpSpec(
  name: name,
  kind: kind,
  family: family,
  arity: arity,
  dest: dest,
  operandTypes: operandTypes,
  mayTrap: mayTrap,
  introducedBy: introducedBy,
);

/// Every standard operation, grouped by family in vocabulary-table order.
final List<OpSpec> standardOps = [
  // ── Output ──
  _spec(
    'print_i64',
    OpKind.builtin,
    OpFamily.output,
    1,
    false,
    ['int'],
    _noTrap,
    'LANG-MATRIX G2',
  ),
  _spec(
    'putchar',
    OpKind.builtin,
    OpFamily.output,
    1,
    false,
    ['int'],
    _noTrap,
    'BF07',
  ),
  _spec(
    'print_str',
    OpKind.op,
    OpFamily.output,
    1,
    false,
    ['str'],
    _noTrap,
    'LANG-FULL E4',
  ),
  _spec(
    'write_i64',
    OpKind.builtin,
    OpFamily.output,
    1,
    false,
    ['int'],
    _noTrap,
    lang83pr1b,
  ),
  // ── Strings ──
  _spec(
    'str_const',
    OpKind.op,
    OpFamily.string,
    1,
    true,
    ['literal'],
    _noTrap,
    'LANG-FULL E4',
  ),
  _spec(
    'str_len',
    OpKind.op,
    OpFamily.string,
    1,
    true,
    ['str'],
    _noTrap,
    'LANG-FULL E4',
  ),
  _spec(
    'str_index',
    OpKind.op,
    OpFamily.string,
    2,
    true,
    ['str', 'int'],
    _boundsOnly,
    'LANG-FULL E4',
  ),
  _spec(
    'str_slice',
    OpKind.op,
    OpFamily.string,
    3,
    true,
    ['str', 'int', 'int'],
    _boundsOnly,
    'LANG-FULL E4',
  ),
  _spec(
    'str_concat',
    OpKind.op,
    OpFamily.string,
    2,
    true,
    ['str', 'str'],
    _overflowOnly,
    'LANG-FULL E4',
  ),
  _spec(
    'str_eq',
    OpKind.op,
    OpFamily.string,
    2,
    true,
    ['str', 'str'],
    _noTrap,
    'LANG-FULL E4',
  ),
  _spec(
    'str_cmp',
    OpKind.op,
    OpFamily.string,
    2,
    true,
    ['str', 'str'],
    _noTrap,
    'LANG-FULL E4',
  ),
  // ── Arithmetic ──
  _spec(
    'add',
    OpKind.op,
    OpFamily.arithmetic,
    2,
    true,
    _binNum,
    _noTrap,
    'IIR core',
  ),
  _spec(
    'sub',
    OpKind.op,
    OpFamily.arithmetic,
    2,
    true,
    _binNum,
    _noTrap,
    'IIR core',
  ),
  _spec(
    'mul',
    OpKind.op,
    OpFamily.arithmetic,
    2,
    true,
    _binNum,
    _noTrap,
    'IIR core',
  ),
  _spec(
    'div',
    OpKind.op,
    OpFamily.arithmetic,
    2,
    true,
    _binNum,
    _divZeroOnly,
    'IIR core',
  ),
  _spec(
    'mod',
    OpKind.op,
    OpFamily.arithmetic,
    2,
    true,
    _binNum,
    _divZeroOnly,
    'IIR core',
  ),
  _spec(
    'neg',
    OpKind.op,
    OpFamily.arithmetic,
    1,
    true,
    _unNum,
    _noTrap,
    'IIR core',
  ),
  _spec(
    'i64_div_floor',
    OpKind.op,
    OpFamily.arithmetic,
    2,
    true,
    _binI64,
    _divZeroOrOverflow,
    lang83pr1b,
  ),
  _spec(
    'i64_mod_floor',
    OpKind.op,
    OpFamily.arithmetic,
    2,
    true,
    _binI64,
    _divZeroOnly,
    lang83pr1b,
  ),
  _spec(
    'i64_add_ovf',
    OpKind.op,
    OpFamily.arithmetic,
    2,
    true,
    _binI64,
    _overflowOnly,
    lang83pr4,
  ),
  _spec(
    'i64_sub_ovf',
    OpKind.op,
    OpFamily.arithmetic,
    2,
    true,
    _binI64,
    _overflowOnly,
    lang83pr4,
  ),
  _spec(
    'i64_mul_ovf',
    OpKind.op,
    OpFamily.arithmetic,
    2,
    true,
    _binI64,
    _overflowOnly,
    lang83pr4,
  ),
  _spec(
    'i64_neg_ovf',
    OpKind.op,
    OpFamily.arithmetic,
    1,
    true,
    _unI64,
    _overflowOnly,
    lang83pr4,
  ),
  // ── Comparison ──
  _spec(
    'cmp_eq',
    OpKind.op,
    OpFamily.comparison,
    2,
    true,
    _binNum,
    _noTrap,
    'IIR core',
  ),
  _spec(
    'cmp_ne',
    OpKind.op,
    OpFamily.comparison,
    2,
    true,
    _binNum,
    _noTrap,
    'IIR core',
  ),
  _spec(
    'cmp_lt',
    OpKind.op,
    OpFamily.comparison,
    2,
    true,
    _binNum,
    _noTrap,
    'IIR core',
  ),
  _spec(
    'cmp_le',
    OpKind.op,
    OpFamily.comparison,
    2,
    true,
    _binNum,
    _noTrap,
    'IIR core',
  ),
  _spec(
    'cmp_gt',
    OpKind.op,
    OpFamily.comparison,
    2,
    true,
    _binNum,
    _noTrap,
    'IIR core',
  ),
  _spec(
    'cmp_ge',
    OpKind.op,
    OpFamily.comparison,
    2,
    true,
    _binNum,
    _noTrap,
    'IIR core',
  ),
  // ── Float math ──
  _spec(
    'f64_sqrt',
    OpKind.op,
    OpFamily.float,
    1,
    true,
    _unF64,
    _noTrap,
    'ALGOL AL8',
  ),
  _spec(
    'f64_sin',
    OpKind.op,
    OpFamily.float,
    1,
    true,
    _unF64,
    _noTrap,
    'ALGOL AL8',
  ),
  _spec(
    'f64_cos',
    OpKind.op,
    OpFamily.float,
    1,
    true,
    _unF64,
    _noTrap,
    'ALGOL AL8',
  ),
  _spec(
    'f64_ln',
    OpKind.op,
    OpFamily.float,
    1,
    true,
    _unF64,
    _noTrap,
    'ALGOL AL8',
  ),
  _spec(
    'f64_exp',
    OpKind.op,
    OpFamily.float,
    1,
    true,
    _unF64,
    _noTrap,
    'ALGOL AL8',
  ),
  _spec(
    'f64_atan',
    OpKind.op,
    OpFamily.float,
    1,
    true,
    _unF64,
    _noTrap,
    'ALGOL AL8',
  ),
  _spec(
    'f64_tan',
    OpKind.op,
    OpFamily.float,
    1,
    true,
    _unF64,
    _noTrap,
    'ALGOL AL8',
  ),
  _spec(
    'f64_pow',
    OpKind.op,
    OpFamily.float,
    2,
    true,
    _binF64,
    _noTrap,
    'ALGOL AL-pow',
  ),
  _spec(
    'f64_add',
    OpKind.op,
    OpFamily.float,
    2,
    true,
    _binF64,
    _noTrap,
    lang83pr6c,
  ),
  _spec(
    'f64_sub',
    OpKind.op,
    OpFamily.float,
    2,
    true,
    _binF64,
    _noTrap,
    lang83pr6c,
  ),
  _spec(
    'f64_mul',
    OpKind.op,
    OpFamily.float,
    2,
    true,
    _binF64,
    _noTrap,
    lang83pr6c,
  ),
  _spec(
    'f64_div',
    OpKind.op,
    OpFamily.float,
    2,
    true,
    _binF64,
    _noTrap,
    lang83pr6c,
  ),
  _spec(
    'f64_neg',
    OpKind.op,
    OpFamily.float,
    1,
    true,
    _unF64,
    _noTrap,
    lang83pr6c,
  ),
  _spec(
    'f64_signbit',
    OpKind.op,
    OpFamily.float,
    1,
    true,
    _unF64,
    _noTrap,
    lang83pr6c,
  ),
  _spec(
    'f64_class',
    OpKind.op,
    OpFamily.float,
    1,
    true,
    _unF64,
    _noTrap,
    lang83pr7b,
  ),
  _spec(
    'f64_digits',
    OpKind.op,
    OpFamily.float,
    1,
    true,
    _unF64,
    _noTrap,
    lang83pr7b,
  ),
  _spec(
    'f64_exp10',
    OpKind.op,
    OpFamily.float,
    1,
    true,
    _unF64,
    _noTrap,
    lang83pr7b,
  ),
  // ── Conversions ──
  _spec(
    'int_to_real',
    OpKind.op,
    OpFamily.conversion,
    1,
    true,
    ['int'],
    _noTrap,
    'LANG-FULL E8',
  ),
  _spec(
    'real_to_int_trunc',
    OpKind.op,
    OpFamily.conversion,
    1,
    true,
    _unF64,
    _convRangeOnly,
    'LANG-FULL E8',
  ),
  _spec(
    'real_to_int_floor',
    OpKind.op,
    OpFamily.conversion,
    1,
    true,
    _unF64,
    _convRangeOnly,
    'LANG-FULL E8',
  ),
  // ── Dynamic values ──
  _spec(
    'dyn_box_int',
    OpKind.builtin,
    OpFamily.dynamic,
    1,
    true,
    _unI64,
    _noTrap,
    lang83pr7f,
  ),
  _spec(
    'dyn_unbox_int',
    OpKind.builtin,
    OpFamily.dynamic,
    1,
    true,
    _unDyn,
    _noTrap,
    lang83pr7f,
  ),
  _spec(
    'dyn_tag',
    OpKind.builtin,
    OpFamily.dynamic,
    1,
    true,
    _unDyn,
    _noTrap,
    lang83pr7f,
  ),
  _spec(
    'dyn_pair_new',
    OpKind.builtin,
    OpFamily.dynamic,
    2,
    true,
    ['dyn', 'dyn'],
    _noTrap,
    lang83pr7f,
  ),
  _spec(
    'dyn_pair_first',
    OpKind.builtin,
    OpFamily.dynamic,
    1,
    true,
    _unDyn,
    _noTrap,
    lang83pr7f,
  ),
  _spec(
    'dyn_pair_rest',
    OpKind.builtin,
    OpFamily.dynamic,
    1,
    true,
    _unDyn,
    _noTrap,
    lang83pr7f,
  ),
  _spec(
    'dyn_is_pair',
    OpKind.builtin,
    OpFamily.dynamic,
    1,
    true,
    _unDyn,
    _noTrap,
    lang83pr7f,
  ),
  _spec(
    'dyn_is_nil',
    OpKind.builtin,
    OpFamily.dynamic,
    1,
    true,
    _unDyn,
    _noTrap,
    lang83pr7f,
  ),
  _spec(
    'dyn_nil',
    OpKind.builtin,
    OpFamily.dynamic,
    0,
    true,
    const [],
    _noTrap,
    lang83pr7f,
  ),
  _spec(
    'dyn_symbol',
    OpKind.builtin,
    OpFamily.dynamic,
    1,
    true,
    ['literal'],
    _noTrap,
    lang83pr7f,
  ),
  // ── Errors ──
  const OpSpec(
    name: 'trap',
    kind: OpKind.op,
    family: OpFamily.error,
    arity: 1,
    dest: false,
    operandTypes: ['kind'],
    mayTrap: _anyRegisteredKind,
    terminator: true,
    introducedBy: lang83pr1b,
  ),
];

/// The name prefixes the native and JIT backends dispatch on.
const List<String> dispatchPrefixes = [
  'add_',
  'sub_',
  'mul_',
  'div_',
  'mod_',
  'neg_',
  'not_',
  'and_',
  'or_',
  'xor_',
  'shl_',
  'shr_',
  'cmp_',
  'ret_',
  'mov_',
  'const_',
  'dyn_',
];

/// Registry names that start with a dispatch prefix *on purpose*.
const List<String> grandfatheredPrefixedNames = [
  'cmp_eq',
  'cmp_ne',
  'cmp_lt',
  'cmp_le',
  'cmp_gt',
  'cmp_ge',
  'dyn_box_int',
  'dyn_unbox_int',
  'dyn_tag',
  'dyn_pair_new',
  'dyn_pair_first',
  'dyn_pair_rest',
  'dyn_is_pair',
  'dyn_is_nil',
  'dyn_nil',
  'dyn_symbol',
];

// ---------------------------------------------------------------------------
// Lookups
// ---------------------------------------------------------------------------

/// Look up a registry entry by name.
OpSpec? lookup(String name) {
  for (final s in standardOps) {
    if (s.name == name) {
      return s;
    }
  }
  return null;
}

/// The registry entry an instruction invokes, if any.
OpSpec? registryEntry(IIRInstr instr) {
  if (instr.op == 'call_builtin') {
    if (instr.srcs.isEmpty) {
      return null;
    }
    final first = instr.srcs.first;
    if (first is! OpVar) {
      return null;
    }
    final spec = lookup(first.name);
    if (spec != null && spec.kind == OpKind.builtin) {
      return spec;
    }
    return null;
  }
  final spec = lookup(instr.op);
  if (spec != null && spec.kind == OpKind.op) {
    return spec;
  }
  return null;
}

/// The registry name an instruction invokes, if any.
String? registryName(IIRInstr instr) => registryEntry(instr)?.name;

/// `true` if [op] is a registry entry of kind [OpKind.op].
bool isStandardOpMnemonic(String op) {
  final spec = lookup(op);
  return spec != null && spec.kind == OpKind.op;
}

/// The name-rule violation for [name], or null if it is acceptable.
String? nameRuleViolation(String name) {
  if (grandfatheredPrefixedNames.contains(name)) {
    return null;
  }
  for (final p in dispatchPrefixes) {
    if (name.startsWith(p)) {
      var rest = name;
      while (rest.endsWith('_')) {
        rest = rest.substring(0, rest.length - 1);
      }
      final dn = debugEscape(name);
      final dp = debugEscape(p);
      return '"$dn" starts with the dispatch prefix "$dp": '
          'native/JIT backends would capture it with an existing '
          'lowering arm instead of refusing it; name it type-first '
          '(e.g. "i64_$rest")';
    }
  }
  return null;
}

/// The source-language tokens no IIR vocabulary name may contain.
const List<String> languageTokens = [
  'py',
  'python',
  'python2',
  'python3',
  'cpython',
  'js',
  'javascript',
  'ecma',
  'ecmascript',
  'node',
  'ts',
  'typescript',
  'rb',
  'ruby',
  'pl',
  'perl',
  'php',
  'lisp',
  'scheme',
  'clojure',
  'twig',
  'mccarthy',
  'basic',
  'algol',
  'cobol',
  'fortran',
  'flowmatic',
  'brainfuck',
  'macsyma',
  'maxima',
  'wolfram',
  'mathematica',
  'lua',
  'elixir',
  'erlang',
  'haskell',
  'ocaml',
  'swift',
  'csharp',
  'java',
  'kotlin',
  'scala',
  'golang',
  'rust',
  'smalltalk',
  'pascal',
];

bool _isAsciiUpper(int c) => c >= 0x41 && c <= 0x5A;
bool _isAsciiLower(int c) => c >= 0x61 && c <= 0x7A;
bool _isAsciiDigit(int c) => c >= 0x30 && c <= 0x39;

/// The words of an IIR vocabulary name: the parts between `_`, `.`
/// and `-`, each followed by its camelCase words when it has more
/// than one.
List<String> _nameWords(String name) {
  final words = <String>[];
  // NOTE: private in the reference; exposed here for white-box tests.
  for (final part in name.split(RegExp('[_.-]'))) {
    if (part.isEmpty) {
      continue;
    }
    words.add(part);
    final bytes = part.codeUnits;
    var start = 0;
    final camel = <String>[];
    for (var i = 1; i < bytes.length; i++) {
      final prev = bytes[i - 1];
      final cur = bytes[i];
      final nextLower = i + 1 < bytes.length && _isAsciiLower(bytes[i + 1]);
      final boundary =
          _isAsciiUpper(cur) &&
          (_isAsciiLower(prev) ||
              _isAsciiDigit(prev) ||
              (_isAsciiUpper(prev) && nextLower));
      if (boundary) {
        camel.add(part.substring(start, i));
        start = i;
      }
    }
    if (camel.isNotEmpty) {
      camel.add(part.substring(start));
      words.addAll(camel);
    }
  }
  return words;
}

String _toAsciiLowercase(String s) {
  final out = StringBuffer();
  for (var i = 0; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (c >= 0x41 && c <= 0x5A) {
      out.writeCharCode(c + 0x20);
    } else {
      out.writeCharCode(c);
    }
  }
  return out.toString();
}

/// The language-neutrality violation for an IIR vocabulary name, or
/// null if it names no source language.
String? languageNameViolation(String name) {
  for (final part in _nameWords(name)) {
    final lower = _toAsciiLowercase(part);
    var stem = lower;
    while (stem.isNotEmpty &&
        stem.codeUnitAt(stem.length - 1) >= 0x30 &&
        stem.codeUnitAt(stem.length - 1) <= 0x39) {
      stem = stem.substring(0, stem.length - 1);
    }
    final quotedName = '"${debugEscape(name)}"';
    final quotedPart = '"${debugEscape(part)}"';
    if (languageTokens.contains(lower) || languageTokens.contains(stem)) {
      return '$quotedName contains $quotedPart, '
          "a source language's name: the IIR is "
          'language-neutral (LANG83 PR7), so the compiler of that language must '
          'translate its semantics into neutral ops (or a module-local helper)';
    } else if (lower.endsWith('error') || lower.endsWith('exception')) {
      return '$quotedName contains $quotedPart, '
          "which reads as a language's exception class: "
          'a trap kind names a machine-level condition (LANG83 PR7), and a '
          "compiler maps its language's error onto one";
    }
  }
  return null;
}

/// Check a backend's `OP_SUPPORT` table against the registry.
///
/// Returns normally when the table is complete; otherwise throws a
/// [FormatException] whose message is the `"; "`-joined problem list.
/// (The reference returns `Result<(), String>`; per lane convention a
/// string error becomes a thrown `FormatException` with the text
/// verbatim.)
void checkOpSupportTable(List<(String, OpSupport)> table) {
  final problems = <String>[];
  for (final spec in standardOps) {
    final count = table.where((e) => e.$1 == spec.name).length;
    if (count == 0) {
      problems.add('undeclared standard op "${spec.name}"');
    } else if (count != 1) {
      problems.add('standard op "${spec.name}" declared $count times');
    }
  }
  for (final (name, _) in table) {
    if (lookup(name) == null) {
      problems.add('"$name" is declared but is not a standard op');
    }
  }
  if (problems.isNotEmpty) {
    throw FormatException(problems.join('; '));
  }
}

/// Look [name] up in a backend's `OP_SUPPORT` table.
OpSupport supportFromTable(List<(String, OpSupport)> table, String name) {
  for (final (n, s) in table) {
    if (n == name) {
      return s;
    }
  }
  return const Refused("not declared in this backend's OP_SUPPORT table");
}
