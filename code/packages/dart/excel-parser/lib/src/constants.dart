/// Constants, version strings, limits, and structural bounds for the Excel parser.
///
/// Standing Rule #20: All magic numbers, structural bounds, and limits are
/// defined as named constants here rather than scattered inline.
library;

import 'package:coding_adventures_parser/parser.dart' show maxDepthCeiling;

/// The semantic version string of the Excel parser package.
const String excelParserPackageVersion = '0.1.0';

/// The canonical default Excel edition version string.
const String defaultExcelParserVersion = 'excel';

/// Supported Excel parser editions list.
const List<String> supportedExcelParserVersions = <String>[
  defaultExcelParserVersion,
];

/// Maximum allowed token count for an input stream.
///
/// Prevents CWE-400 resource exhaustion via huge token sequences.
const int maxTokenCount = 65536;

/// Maximum allowed combined delimiter nesting depth.
///
/// Prevents CWE-674 call stack exhaustion via deeply nested parentheses,
/// array constants, or structured-reference brackets. One counter covers all
/// three delimiter kinds, so mixed nesting such as `({([...` cannot multiply
/// the ceiling.
///
/// Why 20, not Excel's own 64 (temporary)
/// --------------------------------------
///
/// The shared grammar parser now refuses any parse that would hold more
/// than its fixed frame budget (`maxFrameDepth`, 2,048 frame units). The
/// budget keeps the parser at four times headroom below the smallest stack
/// overflow measured on the Dart VM (9,480 units, fresh process) (#22210).
/// The formula grammar is a deep precedence ladder, so one delimiter level
/// costs a lot of that budget. Measured with the limits lifted:
///
///     nesting shape, per delimiter level           frame units per level
///     -------------------------------------------  ---------------------
///     `((((1))))`                                                    58
///     `SUM(SUM(SUM(1)))`                                             70
///     `IF(1,IF(1,IF(1,1,0),0),0)`                                    74
///     `1=1&1+1*1^-IF(1, ... ,0)%`, one operator per precedence       94
///     level in front of each nested call (the worst case found)
///
/// At 64 levels that worst case needs about 6,100 units, only 1.6 times
/// below the overflow; plain parentheses need 3,776 (2.5 times) and `IF(`
/// 4,800 (2.0 times). That is the headroom the old ceiling of 64 had,
/// about 2 to 2.7 times for ordinary shapes. Under [maxRuleDepth] the
/// worst case still parses at 20 levels (with `(A1,B1)` innermost) and is
/// refused at 21, so the ceiling is 20: every formula this check admits
/// fits the parser's budget. A searched mix of every operator, function,
/// reference and array shape found nothing cheaper per level to break.
///
/// This is temporary. Slimming the parser's per-rule frames (the
/// engine-slimming follow-up to #22210) is expected to bring back Excel's
/// documented limit of 64 at the same four times headroom.
///
/// Should some shape the search missed still reach the parser's limit
/// first, `ExcelParser.parse` reports it as the same
/// `ExcelParseException.nestingTooDeep()`, never as the parser's own error.
const int maxNestingDepth = 20;

/// The grammar parser's rule-depth limit (`GrammarParserOptions.maxDepth`)
/// used whenever the caller does not choose one.
///
/// The parser's own default of 256 rules runs out first on this grammar
/// (a dozen or more rules per delimiter level), at 19 levels of the worst case
/// above. The ceiling of 1,024 lets the frame budget be the limit instead,
/// which adds one level. It is safe: the frame budget still keeps the stack
/// at four times headroom whatever this says, and [maxNestingDepth] bounds
/// the tree to a few hundred levels, far below what the tree walkers handle.
const int maxRuleDepth = maxDepthCeiling;

/// Canonical token type for left parenthesis.
const String tokenTypeLParen = 'LPAREN';

/// Canonical token type for right parenthesis.
const String tokenTypeRParen = 'RPAREN';

/// Canonical token type for left brace (array constants).
const String tokenTypeLBrace = 'LBRACE';

/// Canonical token type for right brace (array constants).
const String tokenTypeRBrace = 'RBRACE';

/// Canonical token type for left bracket (nested structured references).
const String tokenTypeLBracket = 'LBRACKET';

/// Canonical token type for right bracket (nested structured references).
const String tokenTypeRBracket = 'RBRACKET';

/// Token type for identifiers before reference normalization.
const String tokenTypeName = 'NAME';

/// Token type for numeric literals before reference normalization.
const String tokenTypeNumber = 'NUMBER';

/// Token type for runs of ASCII space characters (insignificant for adjacency).
const String tokenTypeSpace = 'SPACE';

/// Token type for the range operator `:`.
const String tokenTypeColon = 'COLON';

/// Token type for whole-column range endpoints (`A` in `A:B`).
const String tokenTypeColumnRef = 'COLUMN_REF';

/// Token type for whole-row range endpoints (`1` in `1:10`).
const String tokenTypeRowRef = 'ROW_REF';
