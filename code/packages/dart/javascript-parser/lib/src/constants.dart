/// Constants, limits, and token identifiers for the JavaScript parser.
///
/// Standing Rule #20: All magic numbers, limits, and configuration values are
/// isolated in this module.
library;

/// Semantic version of the JavaScript parser package.
const String javascriptParserPackageVersion = '0.1.0';

/// Canonical default JavaScript edition version string for parsing.
const String defaultJavascriptParserVersion = 'javascript';

/// Supported JavaScript and ECMAScript edition version strings for parsing.
const List<String> supportedJavascriptParserVersions = <String>[
  'javascript',
  'es1',
  'es3',
  'es5',
  'es2015',
  'es2016',
  'es2017',
  'es2018',
  'es2019',
  'es2020',
  'es2021',
  'es2022',
  'es2023',
  'es2024',
  'es2025',
];

/// Closed mapping from user-supplied edition strings to canonical version strings.
const Map<String, String> javascriptParserVersionAliases = <String, String>{
  'javascript': 'javascript',
  '': 'javascript',
  'es1': 'es1',
  'es3': 'es3',
  'es5': 'es5',
  'es6': 'es2015',
  'es2015': 'es2015',
  'es2016': 'es2016',
  'es2017': 'es2017',
  'es2018': 'es2018',
  'es2019': 'es2019',
  'es2020': 'es2020',
  'es2021': 'es2021',
  'es2022': 'es2022',
  'es2023': 'es2023',
  'es2024': 'es2024',
  'es2025': 'es2025',
};

/// Maximum allowed token count for a single JavaScript source compilation.
///
/// Prevents CWE-400 memory exhaustion attacks from adversarial streams.
const int maxTokenCount = 65536;

/// Maximum allowed delimiter and prefix-operator nesting depth.
///
/// Prevents CWE-674 uncontrolled recursion stack overflow attacks.
///
/// Parentheses, braces, brackets, and consecutive prefix operators share one
/// combined depth counter bounded safely inside the Dart VM stack capacity.
const int maxNestingDepth = 64;

/// Token type names for parentheses.
const String tokenTypeLParen = 'LPAREN';
const String tokenTypeRParen = 'RPAREN';

/// Token type names for curly braces.
const String tokenTypeLBrace = 'LBRACE';
const String tokenTypeRBrace = 'RBRACE';

/// Token type names for brackets.
const String tokenTypeLBracket = 'LBRACKET';
const String tokenTypeRBracket = 'RBRACKET';

/// Token type names for prefix operators.
const String tokenTypeBang = 'BANG';
const String tokenTypeTilde = 'TILDE';
const String tokenTypePlus = 'PLUS';
const String tokenTypeMinus = 'MINUS';
const String tokenTypePlusPlus = 'PLUS_PLUS';
const String tokenTypeMinusMinus = 'MINUS_MINUS';

/// Keyword values that act as unary prefix operators in JavaScript.
const Set<String> prefixOperatorKeywords = <String>{
  'typeof',
  'void',
  'delete',
  'await',
  'yield',
};
