/// Constants, version strings, limits, and structural bounds for the VHDL parser.
///
/// Standing Rule #20: All magic numbers, structural bounds, and limits are
/// defined as named constants here rather than scattered inline.
library;

import 'package:coding_adventures_parser/parser.dart' show maxDepthCeiling;

/// The semantic version string of the VHDL parser package.
const String vhdlParserPackageVersion = '0.1.0';

/// Canonical default VHDL edition (IEEE 1076-2008), matching the TypeScript lane.
const String defaultVhdlParserVersion = '2008';

/// Supported canonical VHDL parser editions.
const List<String> supportedVhdlParserVersions = <String>[
  '1987',
  '1993',
  '2002',
  '2008',
  '2019'
];

/// Maps every accepted caller spelling to its canonical edition.
const Map<String, String> vhdlParserVersionAliases = <String, String>{
  '1987': '1987',
  'vhdl1987': '1987',
  '1993': '1993',
  'vhdl1993': '1993',
  '2002': '2002',
  'vhdl2002': '2002',
  '2008': '2008',
  'vhdl2008': '2008',
  '2019': '2019',
  'vhdl2019': '2019',
};

/// Maximum allowed token count for an input stream.
///
/// Prevents CWE-400 resource exhaustion via huge token sequences.
const int maxTokenCount = 65536;

/// Maximum allowed combined nesting depth.
///
/// Prevents CWE-674 call stack exhaustion. One counter covers parentheses,
/// block-opening statements (`if`, `case`, `loop`, `process`, `block`,
/// `generate`) and runs of prefix operators, because VHDL nests without any
/// delimiter at all (`if a then if b then ...`, `not not not x`).
///
/// Why 17, not 64 (temporary)
/// --------------------------
///
/// The shared grammar parser now refuses any parse that would hold more
/// than its fixed frame budget (`maxFrameDepth`, 2,048 frame units). The
/// budget keeps the parser at four times headroom below the smallest stack
/// overflow measured on the Dart VM (9,480 units, fresh process) (#22210).
/// Measured with the limits lifted, one counted level costs:
///
///     nesting shape, per counted level                 frame units per level
///     -----------------------------------------------  ---------------------
///     `if a then ...`, `for ... loop`                                    14
///     `case s is when others => ...`                                     18
///     `not not not a` (prefix run)                                        8
///     `y <= ((((a))))`                                                   54
///     `y <= (a, (a, (a, a)))` (aggregates)                               83
///     `a and a = a sll a + a & a * - (a, ...)`, one operator            108
///     per precedence level before each nested aggregate (the worst
///     case found)
///
/// At 64 levels, plain parentheses need 3,561 units (2.7 times below the
/// overflow), aggregates 5,417 (1.75 times), and the worst case 7,017 (1.35
/// times). That is the headroom the old ceiling of 64 had. Under
/// [maxRuleDepth] the worst case still parses at 17 levels and is refused
/// at 18, in every edition, so the ceiling is 17: every design this check
/// admits fits the parser's budget. A searched mix of operators,
/// aggregates, prefix runs and statement contexts found nothing cheaper per
/// level to break.
///
/// This is temporary. Slimming the parser's per-rule frames (the
/// engine-slimming follow-up to #22210) is expected to bring 64 back at the
/// same four times headroom.
///
/// Should some shape the search missed still reach the parser's limit
/// first, `VhdlParser.parse` reports it as the same
/// `VhdlParseException.nestingTooDeep()`, never as the parser's own error.
const int maxNestingDepth = 17;

/// The grammar parser's rule-depth limit (`GrammarParserOptions.maxDepth`)
/// used whenever the caller does not choose one.
///
/// The parser's own default of 256 rules runs out first on this grammar, at
/// 16 levels of the worst case above. The ceiling of 1,024 lets the frame
/// budget be the limit instead, which adds one level. It is safe: the frame
/// budget still keeps the stack at four times headroom whatever this says,
/// and [maxNestingDepth] bounds the tree to a few hundred levels, far below
/// what the tree walkers handle.
const int maxRuleDepth = maxDepthCeiling;

/// Canonical token type for left parenthesis.
const String tokenTypeLParen = 'LPAREN';

/// Canonical token type for right parenthesis.
const String tokenTypeRParen = 'RPAREN';

/// Canonical token type for reserved words (lowercased by the lexer).
const String tokenTypeKeyword = 'KEYWORD';

/// Canonical token type for the unary and binary plus operator.
const String tokenTypePlus = 'PLUS';

/// Canonical token type for the unary and binary minus operator.
const String tokenTypeMinus = 'MINUS';

/// Keyword that closes a block-opening statement (`end if`, `end loop`, ...).
const String keywordEnd = 'end';

/// Keyword that may separate `end` from `process` (`end postponed process`).
const String keywordPostponed = 'postponed';

/// Keyword that ends the condition of an `if` statement.
const String keywordThen = 'then';

/// Keyword that ends the header of a generate statement.
const String keywordGenerate = 'generate';

/// Keyword that opens an `if` statement or an `if ... generate` header.
const String keywordIf = 'if';

/// Keywords that open a nesting level and are closed by `end <keyword>`.
const Set<String> openerKeywords = <String>{
  keywordIf,
  'case',
  'loop',
  'process',
  'block',
  keywordGenerate,
};

/// Keywords that act as prefix operators and may chain without delimiters.
const Set<String> prefixOperatorKeywords = <String>{'not', 'abs'};
